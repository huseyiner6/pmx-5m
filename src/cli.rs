use crate::config::{Config, ConfigError};
use crate::data::cex_volatility::{
    compute_volatility_estimate, offline_fixture_ticks, VolatilitySample,
};
use crate::execution::rate_limited_client::{CurlTransport, RateLimitedClient};
use crate::risk::kill_switch::{
    first_run_block, write_stop_trading_with_audit, KillSwitchError, RunBlock, StopTradingFile,
};
use crate::state::repositories::{
    record_book_snapshot, record_decision, record_fee_snapshot, record_market_window,
    record_raw_payload_index, record_risk_gate_evaluation, update_market_window_fee_fields,
    BookSnapshotRecord, DecisionRecord, FeeSnapshotRecord, MarketWindowFeeUpdate,
    MarketWindowRecord, RawPayloadIndexRecord, RiskGateEvaluationRecord,
};
use crate::state::sqlite::initialize_database;
use crate::strategy::ambiguity_model::apply_basis_probability_shrink;
use crate::strategy::ev_model::{evaluate_decision, DecisionInput, DecisionOutput, DecisionSide};
use crate::strategy::fee_model::{compute_fee_per_share, validate_tick_size, FeeModelInput};
use crate::strategy::threshold_model::{compute_p_up, stress_test_p_up, ThresholdModelInput};
use crate::strategy::vwap::{compute_executable_vwap, VwapInput};
use crate::time::clock_skew_guard::{
    aggregate_time_report, evaluate_http_date_offset, evaluate_ntp, evaluate_server_offset,
    ClockSkewThresholds, TimeCheckStatus,
};
use crate::time::monotonic_clock::{MonotonicClock, SystemMonotonicClock};
use crate::time::ntp_monitor::NtpMonitor;
use crate::venue::approvals::{ApprovalsStatus, PUsdBalanceStatus};
use crate::venue::clob_market_info::fetch_clob_market_info;
use crate::venue::fee_schema::fee_schema_from_live;
use crate::venue::geoblock::GeoblockStatus;
use crate::venue::market_discovery::discover_candidates;
use crate::venue::market_rules::{compute_window_key, MarketRules, MarketVerdict};
use crate::venue::orderbook::{parse_orderbook_snapshot, OrderbookSnapshot};
use crate::venue::polymarket_client::{PolymarketClientError, PolymarketReadonlyClient};
use crate::venue::raw_endpoint::RawEndpointClient;
use crate::venue::server_time::unix_time_ms;
use crate::wallet::config_health::WalletConfigHealth;
use crate::wallet::gas_balance::GasBalanceStatus;
use crate::wallet::key_manager::{KeyManager, KeyManagerError};
use crate::wallet::signer_health::SignerHealthReport;
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

const CONFIG_EXAMPLE_PATH: &str = "config.example.toml";

pub const REQUIRED_COMMANDS: &[&str] = &[
    "setup",
    "doctor",
    "latency-probe",
    "shadow",
    "run",
    "panic",
    "reconcile",
    "report",
    "export-ledger",
];

#[derive(Debug)]
pub enum CliError {
    Io(io::Error),
    Config(ConfigError),
    KeyManager(KeyManagerError),
    KillSwitch(KillSwitchError),
    Venue(PolymarketClientError),
    Usage(String),
}

impl CliError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Io(_) => "IO_ERROR",
            Self::Config(_) => "CONFIG_ERROR",
            Self::KeyManager(error) => error.code(),
            Self::KillSwitch(_) => "KILL_SWITCH_ERROR",
            Self::Venue(_) => "VENUE_READONLY_ERROR",
            Self::Usage(_) => "USAGE_ERROR",
        }
    }

    pub fn safe_message(&self) -> String {
        match self {
            Self::Io(error) => format!("I/O failure: {error}"),
            Self::Config(error) => error.to_string(),
            Self::KeyManager(error) => error.safe_message().to_string(),
            Self::KillSwitch(error) => error.to_string(),
            Self::Venue(error) => error.to_string(),
            Self::Usage(message) => message.clone(),
        }
    }

    pub fn to_json(&self) -> String {
        format!(
            "{{\"status\":\"error\",\"error_code\":\"{}\",\"message\":\"{}\"}}",
            self.code(),
            json_escape(&self.safe_message())
        )
    }
}

impl From<io::Error> for CliError {
    fn from(value: io::Error) -> Self {
        Self::Io(value)
    }
}

impl From<ConfigError> for CliError {
    fn from(value: ConfigError) -> Self {
        Self::Config(value)
    }
}

impl From<KeyManagerError> for CliError {
    fn from(value: KeyManagerError) -> Self {
        Self::KeyManager(value)
    }
}

impl From<KillSwitchError> for CliError {
    fn from(value: KillSwitchError) -> Self {
        Self::KillSwitch(value)
    }
}

impl From<PolymarketClientError> for CliError {
    fn from(value: PolymarketClientError) -> Self {
        Self::Venue(value)
    }
}

pub fn run<I, S, W>(args: I, output: &mut W) -> Result<ExitCode, CliError>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
    W: Write,
{
    let args = args.into_iter().map(Into::into).collect::<Vec<String>>();

    if args.is_empty() || has_flag(&args, "--help") || has_flag(&args, "-h") {
        output.write_all(help_text().as_bytes())?;
        return Ok(ExitCode::SUCCESS);
    }

    match args[0].as_str() {
        "setup" => setup_command(&args[1..], output),
        "doctor" => doctor_command(&args[1..], output),
        "latency-probe" => latency_probe_command(&args[1..], output),
        "shadow" => shadow_command(&args[1..], output),
        "run" => run_command(&args[1..], output),
        "panic" => panic_command(&args[1..], output),
        "reconcile" => reconcile_command(&args[1..], output),
        "report" => report_command(&args[1..], output),
        "export-ledger" => export_ledger_command(&args[1..], output),
        other => Err(CliError::Usage(format!("unknown command: {other}"))),
    }
}

pub fn help_text() -> String {
    let commands = REQUIRED_COMMANDS.join("\n  ");
    format!(
        "PMX-5M strict live execution engine\n\nUsage:\n  pmx5m <COMMAND> [OPTIONS]\n\nCommands:\n  {commands}\n\nImplemented commands:\n  pmx5m setup --dry-run\n  pmx5m doctor --offline\n  pmx5m doctor --secrets-check\n  pmx5m doctor --time\n  pmx5m doctor --venue-readonly\n  pmx5m doctor --live-preflight\n  pmx5m latency-probe --time-only\n  pmx5m latency-probe --feeds\n  pmx5m shadow --windows N --data-only\n  pmx5m shadow --windows N --model-dry-run\n  pmx5m shadow --ev-only --windows 50\n  pmx5m panic --dry-run\n\nFuture command stubs are exposed for contract compatibility and return structured NOT_IMPLEMENTED responses.\n"
    )
}

fn setup_command<W: Write>(args: &[String], output: &mut W) -> Result<ExitCode, CliError> {
    if !has_flag(args, "--dry-run") {
        return future_stub("setup", 2, output);
    }

    let _config = Config::load_from_path(Path::new(CONFIG_EXAMPLE_PATH))?;
    output.write_all(
        b"{\"status\":\"ok\",\"command\":\"setup\",\"dry_run\":true,\"config_source\":\"config.example.toml\",\"actions\":[\"validate_config_schema\",\"plan_sqlite_migration_0001\"],\"writes\":[]}\n",
    )?;
    Ok(ExitCode::SUCCESS)
}

fn doctor_command<W: Write>(args: &[String], output: &mut W) -> Result<ExitCode, CliError> {
    if has_flag(args, "--secrets-check") {
        return doctor_secrets_check_with_env(|name| std::env::var(name).ok(), output);
    }

    if has_flag(args, "--time") {
        return doctor_time(output);
    }

    if has_flag(args, "--venue-readonly") {
        return doctor_venue_readonly(output);
    }

    if has_flag(args, "--live-preflight") {
        return doctor_live_preflight(output);
    }

    if !has_flag(args, "--offline") {
        return future_stub("doctor", 2, output);
    }

    let config_result = Config::load_from_path(Path::new(CONFIG_EXAMPLE_PATH));
    match config_result {
        Ok(config) => {
            let db_path = json_escape(&config.database.path.display().to_string());
            let key_result = KeyManager::load_from_env();
            let signer_health = SignerHealthReport::from_key_manager_result(&key_result);
            let key_status = if signer_health.is_healthy() {
                "pass"
            } else {
                "fail"
            };
            writeln!(
                output,
                "{{\"status\":\"fail\",\"command\":\"doctor\",\"offline\":true,\"checks\":[\
                 {{\"name\":\"config\",\"status\":\"pass\",\"source\":\"config.example.toml\"}},\
                 {{\"name\":\"sqlite_config\",\"status\":\"pass\",\"path\":\"{db_path}\",\"wal\":{}}},\
                 {{\"name\":\"key_manager\",\"status\":\"{key_status}\",\"reason\":\"{}\"}},\
                 {{\"name\":\"time_authority\",\"status\":\"fail\",\"reason\":\"RUN_DOCTOR_TIME_FOR_DETAILS\"}},\
                 {{\"name\":\"venue_readonly\",\"status\":\"fail\",\"reason\":\"RUN_DOCTOR_VENUE_READONLY_FOR_DETAILS\"}}\
                 ],\"panic\":false,\"secrets_logged\":false}}",
                config.database.wal, signer_health.reason
            )?;
        }
        Err(error) => {
            writeln!(
                output,
                "{{\"status\":\"fail\",\"command\":\"doctor\",\"offline\":true,\"checks\":[\
                 {{\"name\":\"config\",\"status\":\"fail\",\"reason\":\"{}\"}}\
                 ],\"panic\":false,\"secrets_logged\":false}}",
                json_escape(&error.to_string())
            )?;
        }
    }

    Ok(ExitCode::from(1))
}

fn doctor_live_preflight<W: Write>(output: &mut W) -> Result<ExitCode, CliError> {
    let config = Config::load_from_path(Path::new(CONFIG_EXAMPLE_PATH))?;

    let wallet_health = WalletConfigHealth::from_config(&config.wallet);
    let wallet_status = if wallet_health.is_healthy() {
        "pass"
    } else {
        "fail"
    };
    let wallet_reason = wallet_health
        .first_issue_str()
        .unwrap_or("WALLET_CONFIG_HEALTHY");

    let key_result = KeyManager::load_from_env();
    let signer_health = SignerHealthReport::from_key_manager_result(&key_result);
    let signer_status = if signer_health.is_healthy() {
        "pass"
    } else {
        "fail"
    };

    let geoblock_status = match std::env::var("PMX5M_GEOBLOCK_STATUS").ok().as_deref() {
        Some("ALLOWED") => GeoblockStatus::Allowed,
        Some("BLOCKED") => GeoblockStatus::Blocked,
        Some("UNKNOWN") => GeoblockStatus::Unknown,
        _ => GeoblockStatus::EndpointUnavailable,
    };
    let geoblock_verdict = geoblock_status.evaluate();
    let geoblock_check_status = if geoblock_verdict.blocks_live_orders() {
        "fail"
    } else {
        "pass"
    };

    let approvals_status = ApprovalsStatus::Unknown;
    let approvals_check_status = if approvals_status.blocks_live_orders() {
        "warn"
    } else {
        "pass"
    };

    let pusd_status = PUsdBalanceStatus::Unknown;
    let pusd_check_status = if pusd_status.blocks_live_orders() {
        "warn"
    } else {
        "pass"
    };

    let gas_status = GasBalanceStatus::Unknown;
    let gas_check_status = if gas_status.blocks_redemption() {
        "warn"
    } else {
        "pass"
    };

    let overall = if !wallet_health.is_healthy()
        || !signer_health.is_healthy()
        || geoblock_verdict.blocks_live_orders()
    {
        "fail"
    } else if approvals_status.blocks_live_orders()
        || pusd_status.blocks_live_orders()
        || gas_status.blocks_redemption()
    {
        "warn"
    } else {
        "pass"
    };

    writeln!(
        output,
        "{{\"status\":\"{overall}\",\"command\":\"doctor\",\"live_preflight\":true,\
         \"checks\":[\
         {{\"name\":\"wallet_config\",\"status\":\"{wallet_status}\",\"reason\":\"{wallet_reason}\"}},\
         {{\"name\":\"signer_health\",\"status\":\"{signer_status}\",\"reason\":\"{}\"}},\
         {{\"name\":\"geoblock\",\"status\":\"{geoblock_check_status}\",\"verdict\":\"{}\"}},\
         {{\"name\":\"approvals\",\"status\":\"{approvals_check_status}\",\"reason\":\"{}\"}},\
         {{\"name\":\"pusd_balance\",\"status\":\"{pusd_check_status}\",\"reason\":\"{}\"}},\
         {{\"name\":\"gas_balance\",\"status\":\"{gas_check_status}\",\"reason\":\"{}\"}}\
         ],\"unknown\":false,\"secrets_logged\":false}}",
        signer_health.reason,
        geoblock_verdict.as_str(),
        approvals_status.as_str(),
        pusd_status.as_str(),
        gas_status.as_str(),
    )?;

    if overall == "fail" {
        Ok(ExitCode::from(1))
    } else {
        Ok(ExitCode::SUCCESS)
    }
}

fn doctor_venue_readonly<W: Write>(output: &mut W) -> Result<ExitCode, CliError> {
    let config = Config::load_from_path(Path::new(CONFIG_EXAMPLE_PATH))?;
    let client = PolymarketReadonlyClient::new(config.venue.clob_base_url)?;
    let clock = SystemMonotonicClock::start();

    match client.server_time(&clock) {
        Ok(observation) => {
            writeln!(
                output,
                "{{\"status\":\"pass\",\"command\":\"doctor\",\"venue_readonly\":true,\
                 \"sdk_version\":\"{}\",\"client_initialized\":true,\
                 \"server_time_status\":\"pass\",\"server_time_rtt_ms\":{},\
                 \"exchange_offset_ms\":{},\"base_url\":\"{}\"}}",
                crate::venue::polymarket_client::SDK_VERSION_LOCK,
                observation.rtt_ms,
                observation.exchange_offset_ms,
                json_escape(client.base_url())
            )?;
            Ok(ExitCode::SUCCESS)
        }
        Err(PolymarketClientError::ServerTime(
            crate::venue::server_time::ServerTimeError::LiveReadonlyDisabled,
        )) => {
            writeln!(
                output,
                "{{\"status\":\"warn\",\"command\":\"doctor\",\"venue_readonly\":true,\
                 \"sdk_version\":\"{}\",\"client_initialized\":true,\
                 \"server_time_status\":\"skipped\",\"reason\":\"LIVE_READONLY_DISABLED\",\
                 \"base_url\":\"{}\"}}",
                crate::venue::polymarket_client::SDK_VERSION_LOCK,
                json_escape(client.base_url())
            )?;
            Ok(ExitCode::SUCCESS)
        }
        Err(error) => {
            writeln!(
                output,
                "{{\"status\":\"fail\",\"command\":\"doctor\",\"venue_readonly\":true,\
                 \"sdk_version\":\"{}\",\"client_initialized\":true,\
                 \"server_time_status\":\"fail\",\"reason\":\"{}\",\
                 \"base_url\":\"{}\"}}",
                crate::venue::polymarket_client::SDK_VERSION_LOCK,
                json_escape(&error.to_string()),
                json_escape(client.base_url())
            )?;
            Ok(ExitCode::from(1))
        }
    }
}

fn doctor_time<W: Write>(output: &mut W) -> Result<ExitCode, CliError> {
    let config = Config::load_from_path(Path::new(CONFIG_EXAMPLE_PATH))?;
    let thresholds = ClockSkewThresholds {
        warn_server_offset_ms: config.time.warn_server_offset_ms,
        max_server_offset_ms: config.time.max_server_offset_ms,
        max_http_date_offset_ms: config.time.max_server_offset_ms,
    };

    let monotonic_clock = SystemMonotonicClock::start();
    let _monotonic_sample = monotonic_clock.now();
    let os_time_ms = match unix_time_ms() {
        Ok(value) => value,
        Err(error) => {
            writeln!(
                output,
                "{{\"verdict\":\"FAIL\",\"command\":\"doctor\",\"time\":true,\
                 \"checks\":[{{\"name\":\"system_time\",\"status\":\"FAIL\",\"reason\":\"{}\"}}]}}",
                json_escape(&error.to_string())
            )?;
            return Ok(ExitCode::from(1));
        }
    };

    let ntp_status = NtpMonitor::detect();
    let server_time_ms = match configured_i64("PMX5M_POLYMARKET_SERVER_TIME_MS") {
        Some(value) => Some(value),
        None if live_readonly_enabled() => {
            let client = PolymarketReadonlyClient::new(config.venue.clob_base_url.clone())?;
            match client.server_time(&monotonic_clock) {
                Ok(observation) => Some(observation.server_time_ms),
                Err(_) => None,
            }
        }
        None => None,
    };
    let http_date_time_ms = configured_i64("PMX5M_HTTP_DATE_TIME_MS");
    let checks = [
        time_check_json(
            "monotonic_clock",
            "GREEN",
            "MONOTONIC_CLOCK_AVAILABLE",
            None,
            None,
        ),
        check_to_json(&evaluate_ntp(ntp_status.clone())),
        check_to_json(&evaluate_server_offset(
            os_time_ms,
            server_time_ms,
            thresholds,
        )),
        check_to_json(&evaluate_http_date_offset(
            os_time_ms,
            http_date_time_ms,
            thresholds,
        )),
    ];

    let report = aggregate_time_report(vec![
        evaluate_ntp(ntp_status),
        evaluate_server_offset(os_time_ms, server_time_ms, thresholds),
        evaluate_http_date_offset(os_time_ms, http_date_time_ms, thresholds),
    ]);
    let checks_json = checks.join(",");
    writeln!(
        output,
        "{{\"verdict\":\"{}\",\"command\":\"doctor\",\"time\":true,\
         \"checks\":[{}],\"unknown\":false}}",
        report.status_text(),
        checks_json
    )?;

    if report.verdict == TimeCheckStatus::Fail {
        Ok(ExitCode::from(1))
    } else {
        Ok(ExitCode::SUCCESS)
    }
}

fn latency_probe_command<W: Write>(args: &[String], output: &mut W) -> Result<ExitCode, CliError> {
    if has_flag(args, "--feeds") {
        return latency_probe_feeds(output);
    }

    if !has_flag(args, "--time-only") {
        return future_stub("latency-probe", 8, output);
    }

    let config = Config::load_from_path(Path::new(CONFIG_EXAMPLE_PATH))?;
    let clock = SystemMonotonicClock::start();
    let client = PolymarketReadonlyClient::new(config.venue.clob_base_url)?;

    match client.server_time(&clock) {
        Ok(observation) => {
            writeln!(
                output,
                "{{\"verdict\":\"GREEN\",\"command\":\"latency-probe\",\"time_only\":true,\
                 \"live_readonly\":true,\"server_time_rtt_ms\":{},\"exchange_offset_ms\":{}}}",
                observation.rtt_ms, observation.exchange_offset_ms
            )?;
            Ok(ExitCode::SUCCESS)
        }
        Err(crate::venue::polymarket_client::PolymarketClientError::ServerTime(
            crate::venue::server_time::ServerTimeError::LiveReadonlyDisabled,
        )) => {
            writeln!(
                output,
                "{{\"verdict\":\"WARN\",\"command\":\"latency-probe\",\"time_only\":true,\
                 \"live_readonly\":false,\"reason\":\"LIVE_READONLY_DISABLED\",\
                 \"monotonic_clock\":\"GREEN\"}}"
            )?;
            Ok(ExitCode::SUCCESS)
        }
        Err(error) => {
            writeln!(
                output,
                "{{\"verdict\":\"FAIL\",\"command\":\"latency-probe\",\"time_only\":true,\
                 \"live_readonly\":true,\"reason\":\"{}\"}}",
                json_escape(&error.to_string())
            )?;
            Ok(ExitCode::from(1))
        }
    }
}

pub fn doctor_secrets_check_with_env<W, F>(
    env_lookup: F,
    output: &mut W,
) -> Result<ExitCode, CliError>
where
    W: Write,
    F: Fn(&str) -> Option<String>,
{
    let key_result = KeyManager::load_from_env_with(env_lookup);
    let signer_health = SignerHealthReport::from_key_manager_result(&key_result);
    let status = if signer_health.is_healthy() {
        "pass"
    } else {
        "fail"
    };
    let exit_code = if signer_health.is_healthy() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    };

    writeln!(
        output,
        "{{\"status\":\"{status}\",\"command\":\"doctor\",\"secrets_check\":true,\
         \"checks\":[{{\"name\":\"key_manager\",\"status\":\"{status}\",\"reason\":\"{}\"}},\
         {{\"name\":\"signer_health\",\"status\":\"{status}\",\"reason\":\"{}\"}}],\
         \"secrets_logged\":false}}",
        signer_health.reason, signer_health.reason
    )?;
    Ok(exit_code)
}

fn latency_probe_feeds<W: Write>(output: &mut W) -> Result<ExitCode, CliError> {
    let config = Config::load_from_path(Path::new(CONFIG_EXAMPLE_PATH))?;

    if !live_readonly_enabled() {
        writeln!(
            output,
            "{{\"verdict\":\"WARN\",\"command\":\"latency-probe\",\"feeds\":true,\
             \"live_readonly\":false,\"reason\":\"LIVE_READONLY_DISABLED\",\
             \"primary_reference\":\"{}\",\"volatility_feed\":\"{}\"}}",
            json_escape(&config.data.primary_reference),
            json_escape(&config.data.volatility_feed)
        )?;
        return Ok(ExitCode::SUCCESS);
    }

    writeln!(
        output,
        "{{\"verdict\":\"WARN\",\"command\":\"latency-probe\",\"feeds\":true,\
         \"live_readonly\":true,\"reason\":\"FEED_PROBE_NOT_IMPLEMENTED\",\
         \"primary_reference\":\"{}\",\"volatility_feed\":\"{}\",\
         \"max_chainlink_age_ms\":{},\"max_cex_tick_age_ms\":{}}}",
        json_escape(&config.data.primary_reference),
        json_escape(&config.data.volatility_feed),
        config.data.max_chainlink_age_ms,
        config.data.max_cex_tick_age_ms
    )?;
    Ok(ExitCode::SUCCESS)
}

fn shadow_command<W: Write>(args: &[String], output: &mut W) -> Result<ExitCode, CliError> {
    let windows_str = option_value(args, "--windows")
        .ok_or_else(|| CliError::Usage("shadow requires --windows N".to_string()))?;
    let windows: u32 = windows_str.parse().map_err(|_| {
        CliError::Usage(format!(
            "shadow --windows must be a positive integer, got: {windows_str}"
        ))
    })?;

    if has_flag(args, "--discover-only") {
        return shadow_discover_only(windows, output);
    }

    if has_flag(args, "--market-info-only") {
        return shadow_market_info_only(windows, output);
    }

    if has_flag(args, "--data-only") {
        return shadow_data_only(windows, output);
    }

    if has_flag(args, "--model-dry-run") {
        return shadow_model_dry_run(windows, output);
    }

    if has_flag(args, "--ev-only") {
        return shadow_ev_only(windows, output);
    }

    future_stub("shadow", 17, output)
}

fn shadow_discover_only<W: Write>(windows: u32, output: &mut W) -> Result<ExitCode, CliError> {
    if !live_readonly_enabled() {
        writeln!(
            output,
            "{{\"status\":\"warn\",\"command\":\"shadow\",\"discover_only\":true,\
             \"windows_requested\":{windows},\"reason\":\"LIVE_READONLY_DISABLED\",\
             \"candidates\":0}}"
        )?;
        return Ok(ExitCode::SUCCESS);
    }

    let config = Config::load_from_path(Path::new(CONFIG_EXAMPLE_PATH))?;
    let rules = MarketRules {
        slug_prefix: config.market.target_slug_prefix.clone(),
        min_time_remaining_s: config.market.min_time_remaining_s,
        max_time_remaining_s: config.market.max_time_remaining_s,
    };
    let rules_hash_hex = format!("{:016x}", rules.rules_hash());

    let connection = initialize_database(&config.database.path, config.database.wal)
        .map_err(|e| CliError::Usage(e.to_string()))?;

    let clock = SystemMonotonicClock::start();
    let now_ms = unix_time_ms().map_err(|e| CliError::Usage(e.to_string()))?;
    let run_id = format!("shadow-discover-{now_ms}");
    let version = env!("CARGO_PKG_VERSION");

    connection
        .execute_batch(&format!(
            "INSERT INTO runs \
             (run_id, profile, mode, started_at, git_commit, config_hash, binary_version) \
             VALUES ('{run_id}', 'shadow-readonly', 'discover_only', \
             strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), 'unknown', \
             'pmx5m-v{version}', '{version}');"
        ))
        .map_err(|e| CliError::Usage(e.to_string()))?;

    let raw_dir = Path::new("artifacts/sprint_5/raw_payloads");
    let norm_dir = Path::new("artifacts/sprint_5/normalized");
    let dump_dir = Path::new("artifacts/sprint_5/sqlite_dump");
    fs::create_dir_all(raw_dir)?;
    fs::create_dir_all(norm_dir)?;
    fs::create_dir_all(dump_dir)?;

    let raw_client = RawEndpointClient::new(
        config.venue.clob_base_url.clone(),
        RateLimitedClient::new(CurlTransport, 2),
    );

    let results = match discover_candidates(&raw_client, &rules, &clock, now_ms, windows) {
        Ok(r) => r,
        Err(e) => {
            let evidence = format!(
                "# Sprint 5 BLOCKED\n\n\
                 `pmx5m shadow --discover-only --windows {windows}` \
                 failed at live CLOB endpoint.\n\n\
                 ## Error\n\n```\n{e}\n```\n\n\
                 ## Action\n\nVerify network access to the Polymarket CLOB API and retry.\n"
            );
            let _ = fs::write("BLOCKED_WITH_EVIDENCE.md", evidence);
            let _ = fs::write(
                "SPRINT_CURSOR.md",
                "current_sprint: 5\nlast_closed_sprint: 4\n\
                 last_closed_commit: 6400da45acd105ecaad112e3d5a8f50683578d3e\n\
                 sprint_status: BLOCKED\nnext_required_sprint: 5\n\
                 blocked_reason: LIVE_ENDPOINT_FAILED\n\
                 blocked_evidence_file: BLOCKED_WITH_EVIDENCE.md\n",
            );
            writeln!(
                output,
                "{{\"status\":\"blocked\",\"command\":\"shadow\",\"discover_only\":true,\
                 \"windows_requested\":{windows},\"reason\":\"LIVE_ENDPOINT_FAILED\",\
                 \"error\":\"{}\",\"evidence\":\"BLOCKED_WITH_EVIDENCE.md\"}}",
                json_escape(&e.to_string())
            )?;
            return Ok(ExitCode::from(1));
        }
    };

    let mut valid_count = 0usize;
    let mut reject_dist: BTreeMap<String, usize> = BTreeMap::new();
    let mut norm_entries: Vec<String> = Vec::with_capacity(results.len());

    for (idx, disc) in results.iter().enumerate() {
        let raw = &disc.raw_market;
        let hash = raw.payload_hash();
        let slug_safe: String = raw
            .market_slug
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let fname = format!("live_{idx:02}_{slug_safe}.json");
        let fpath = raw_dir.join(&fname);
        let file_written = fs::write(&fpath, &raw.raw_json).is_ok();

        if file_written {
            let cid_opt = if raw.condition_id.is_empty() {
                None
            } else {
                Some(raw.condition_id.clone())
            };
            let _ = record_raw_payload_index(
                &connection,
                &RawPayloadIndexRecord {
                    run_id: run_id.clone(),
                    source: "venue".to_string(),
                    endpoint_or_stream: "/markets".to_string(),
                    condition_id: cid_opt,
                    token_id: None,
                    payload_hash: hash.clone(),
                    file_path: fpath.display().to_string(),
                },
            );
        }

        let verdict_str = disc.verdict.verdict_str().to_string();
        let reject_reason_opt = disc.verdict.reject_reason_str().map(str::to_string);

        if let Some(reason_str) = disc.verdict.reject_reason_str() {
            *reject_dist.entry(reason_str.to_string()).or_insert(0) += 1;
        }

        let (window_key, condition_id_rec, up_token, down_token, end_ms_opt, rem_s_opt) =
            match &disc.verdict {
                MarketVerdict::ValidTradableCandidate {
                    window_key,
                    condition_id,
                    up_token_id,
                    down_token_id,
                    end_time_ms,
                    time_remaining_s,
                } => {
                    valid_count += 1;
                    (
                        window_key.clone(),
                        condition_id.clone(),
                        Some(up_token_id.clone()),
                        Some(down_token_id.clone()),
                        Some(*end_time_ms),
                        Some(*time_remaining_s),
                    )
                }
                MarketVerdict::Rejected { market_slug, .. } => {
                    let cid = if raw.condition_id.is_empty() {
                        market_slug.clone()
                    } else {
                        raw.condition_id.clone()
                    };
                    let wk =
                        compute_window_key(&cid, rules.rules_hash(), raw.end_time_ms.unwrap_or(0));
                    (
                        wk,
                        cid,
                        None::<String>,
                        None::<String>,
                        raw.end_time_ms,
                        None::<i64>,
                    )
                }
            };

        let _ = record_market_window(
            &connection,
            &MarketWindowRecord {
                run_id: run_id.clone(),
                window_key,
                condition_id: condition_id_rec.clone(),
                market_slug: raw.market_slug.clone(),
                up_token_id: up_token,
                down_token_id: down_token,
                end_time_ms: end_ms_opt,
                time_remaining_s: rem_s_opt,
                rules_hash: rules_hash_hex.clone(),
                verdict: verdict_str.clone(),
                reject_reason: reject_reason_opt.clone(),
                raw_payload_hash: hash.clone(),
            },
        );

        let reason_json = reject_reason_opt
            .as_deref()
            .map(|r| format!("\"{}\"", r))
            .unwrap_or_else(|| "null".to_string());
        norm_entries.push(format!(
            "{{\"market_slug\":\"{}\",\"verdict\":\"{verdict_str}\",\
             \"reject_reason\":{reason_json},\"condition_id\":\"{}\"}}",
            json_escape(&raw.market_slug),
            json_escape(&condition_id_rec)
        ));
    }

    let total = results.len();
    let rejected = total - valid_count;

    let norm_content = format!(
        "{{\"run_id\":\"{run_id}\",\"now_ms\":{now_ms},\
         \"total\":{total},\"valid\":{valid_count},\"rejected\":{rejected},\
         \"markets\":[{}]}}",
        norm_entries.join(",")
    );
    let _ = fs::write(norm_dir.join(format!("{run_id}.json")), &norm_content);

    let mw_q = format!("SELECT COUNT(*) FROM market_windows WHERE run_id = '{run_id}';");
    let pi_q = format!("SELECT COUNT(*) FROM raw_payload_index WHERE run_id = '{run_id}';");
    let mw_count = connection.query_single_i64(&mw_q).unwrap_or(0);
    let pi_count = connection.query_single_i64(&pi_q).unwrap_or(0);
    let _ = fs::write(
        dump_dir.join(format!("{run_id}.json")),
        format!(
            "{{\"run_id\":\"{run_id}\",\
             \"market_windows\":{mw_count},\"raw_payload_index\":{pi_count}}}"
        ),
    );

    let dist_pairs: Vec<String> = reject_dist
        .iter()
        .map(|(k, v)| format!("\"{}\":{v}", k))
        .collect();
    writeln!(
        output,
        "{{\"status\":\"ok\",\"command\":\"shadow\",\"discover_only\":true,\
         \"windows_requested\":{windows},\"candidates_fetched\":{total},\
         \"valid\":{valid_count},\"rejected\":{rejected},\
         \"raw_payload_index_rows\":{pi_count},\"market_windows_rows\":{mw_count},\
         \"reject_distribution\":{{{}}}}}",
        dist_pairs.join(",")
    )?;
    Ok(ExitCode::SUCCESS)
}

fn shadow_market_info_only<W: Write>(windows: u32, output: &mut W) -> Result<ExitCode, CliError> {
    if !live_readonly_enabled() {
        writeln!(
            output,
            "{{\"status\":\"warn\",\"command\":\"shadow\",\"market_info_only\":true,\
             \"windows_requested\":{windows},\"reason\":\"LIVE_READONLY_DISABLED\",\
             \"market_info_fetched\":0}}"
        )?;
        return Ok(ExitCode::SUCCESS);
    }

    let config = Config::load_from_path(Path::new(CONFIG_EXAMPLE_PATH))?;
    let rules = MarketRules {
        slug_prefix: config.market.target_slug_prefix.clone(),
        min_time_remaining_s: config.market.min_time_remaining_s,
        max_time_remaining_s: config.market.max_time_remaining_s,
    };
    let rules_hash_hex = format!("{:016x}", rules.rules_hash());

    let connection = initialize_database(&config.database.path, config.database.wal)
        .map_err(|e| CliError::Usage(e.to_string()))?;

    let clock = SystemMonotonicClock::start();
    let now_ms = unix_time_ms().map_err(|e| CliError::Usage(e.to_string()))?;
    let run_id = format!("shadow-market-info-{now_ms}");
    let version = env!("CARGO_PKG_VERSION");

    connection
        .execute_batch(&format!(
            "INSERT INTO runs \
             (run_id, profile, mode, started_at, git_commit, config_hash, binary_version) \
             VALUES ('{run_id}', 'shadow-readonly', 'market_info_only', \
             strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), 'unknown', \
             'pmx5m-v{version}', '{version}');"
        ))
        .map_err(|e| CliError::Usage(e.to_string()))?;

    let raw_dir = Path::new("artifacts/sprint_6/raw_payloads");
    let norm_dir = Path::new("artifacts/sprint_6/normalized");
    let dump_dir = Path::new("artifacts/sprint_6/sqlite_dump");
    fs::create_dir_all(raw_dir)?;
    fs::create_dir_all(norm_dir)?;
    fs::create_dir_all(dump_dir)?;

    let raw_client = RawEndpointClient::new(
        config.venue.clob_base_url.clone(),
        RateLimitedClient::new(CurlTransport, 2),
    );

    let discovery_results = match discover_candidates(&raw_client, &rules, &clock, now_ms, 1000) {
        Ok(r) => r,
        Err(e) => {
            let evidence = format!(
                "# Sprint 6 BLOCKED\n\n\
                 `pmx5m shadow --market-info-only --windows {windows}` \
                 failed at live CLOB markets endpoint.\n\n\
                 ## Error\n\n```\n{e}\n```\n\n\
                 ## Action\n\nVerify network access to the Polymarket CLOB API and retry.\n"
            );
            let _ = fs::write("BLOCKED_WITH_EVIDENCE.md", evidence);
            let _ = fs::write(
                "SPRINT_CURSOR.md",
                "current_sprint: 6\nlast_closed_sprint: 5\n\
                 last_closed_commit: d66d161\n\
                 sprint_status: BLOCKED\nnext_required_sprint: 6\n\
                 blocked_reason: LIVE_ENDPOINT_FAILED\n\
                 blocked_evidence_file: BLOCKED_WITH_EVIDENCE.md\n",
            );
            writeln!(
                output,
                "{{\"status\":\"blocked\",\"command\":\"shadow\",\"market_info_only\":true,\
                 \"windows_requested\":{windows},\"reason\":\"LIVE_ENDPOINT_FAILED\",\
                 \"error\":\"{}\",\"evidence\":\"BLOCKED_WITH_EVIDENCE.md\"}}",
                json_escape(&e.to_string())
            )?;
            return Ok(ExitCode::from(1));
        }
    };

    let mut market_info_count = 0usize;
    let mut fee_snapshot_count = 0usize;
    let mut norm_entries: Vec<String> = Vec::new();
    let mut doc_mismatch_count = 0usize;

    let markets_to_fetch: Vec<_> = discovery_results
        .iter()
        .filter(|d| !d.raw_market.condition_id.is_empty())
        .take(windows as usize)
        .collect();

    for disc in &markets_to_fetch {
        let raw = &disc.raw_market;
        let condition_id = &raw.condition_id;

        let clob_info = match fetch_clob_market_info(&raw_client, condition_id, &clock) {
            Ok(info) => info,
            Err(e) => {
                norm_entries.push(format!(
                    "{{\"condition_id\":\"{}\",\"status\":\"clob_fetch_failed\",\"error\":\"{}\"}}",
                    json_escape(condition_id),
                    json_escape(&e.to_string())
                ));
                continue;
            }
        };

        let slug_safe: String = raw
            .market_slug
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let clob_fname = format!("clob_{market_info_count:02}_{slug_safe}.json");
        let clob_path = raw_dir.join(&clob_fname);
        let _ = fs::write(&clob_path, &clob_info.raw_json);

        let fee_schema = fee_schema_from_live(&raw.raw_json, &clob_info.raw_json);
        let verdict = fee_schema.evaluate();
        let verdict_str = verdict.as_str();
        let fee_rate_live = verdict.fee_rate_live().map(str::to_string);

        if clob_info.doc_live_mismatch {
            doc_mismatch_count += 1;
        }

        let discovery_hash = raw.payload_hash();
        let wk = compute_window_key(
            condition_id,
            rules.rules_hash(),
            raw.end_time_ms.unwrap_or(0),
        );

        let _ = record_raw_payload_index(
            &connection,
            &RawPayloadIndexRecord {
                run_id: run_id.clone(),
                source: "venue".to_string(),
                endpoint_or_stream: format!(
                    "/clob-markets/{}",
                    &condition_id[..condition_id.len().min(10)]
                ),
                condition_id: Some(condition_id.clone()),
                token_id: None,
                payload_hash: clob_info.payload_hash.clone(),
                file_path: clob_path.display().to_string(),
            },
        );

        let disc_verdict_str = disc.verdict.verdict_str().to_string();
        let disc_reject = disc.verdict.reject_reason_str().map(str::to_string);

        let (up_tok, down_tok, end_ms_opt, rem_s_opt) = match &disc.verdict {
            MarketVerdict::ValidTradableCandidate {
                up_token_id,
                down_token_id,
                end_time_ms,
                time_remaining_s,
                ..
            } => (
                Some(up_token_id.clone()),
                Some(down_token_id.clone()),
                Some(*end_time_ms),
                Some(*time_remaining_s),
            ),
            MarketVerdict::Rejected { .. } => (None, None, raw.end_time_ms, None),
        };

        let _ = record_market_window(
            &connection,
            &MarketWindowRecord {
                run_id: run_id.clone(),
                window_key: wk.clone(),
                condition_id: condition_id.clone(),
                market_slug: raw.market_slug.clone(),
                up_token_id: up_tok,
                down_token_id: down_tok,
                end_time_ms: end_ms_opt,
                time_remaining_s: rem_s_opt,
                rules_hash: rules_hash_hex.clone(),
                verdict: disc_verdict_str.clone(),
                reject_reason: disc_reject.clone(),
                raw_payload_hash: discovery_hash.clone(),
            },
        );

        let tick_check = validate_tick_size("0.50", &clob_info.mts).is_ok();
        let _ = record_fee_snapshot(
            &connection,
            &FeeSnapshotRecord {
                run_id: run_id.clone(),
                condition_id: condition_id.clone(),
                window_key: wk.clone(),
                fd_r: fee_schema.fd_r.clone(),
                fd_e: fee_schema.fd_e,
                fd_to: fee_schema.fd_to.clone(),
                tbf: fee_schema.tbf,
                mbf: fee_schema.mbf,
                fees_enabled: fee_schema.fees_enabled.as_str().to_string(),
                fees_enabled_source: fee_schema.fees_enabled_source.as_str().to_string(),
                fee_verdict: verdict_str.to_string(),
                fee_rate_live: fee_rate_live.clone(),
                builder_fee_bps: fee_schema.builder_fee_bps,
                builder_code_enabled: fee_schema.builder_code_enabled,
                mos: Some(clob_info.mos),
                mts: Some(clob_info.mts.clone()),
                source_payload_hash: clob_info.payload_hash.clone(),
                observed_at: now_ms,
                doc_live_mismatch: clob_info.doc_live_mismatch,
                mismatch_detail: clob_info.mismatch_detail.clone(),
            },
        );
        fee_snapshot_count += 1;

        let _ = update_market_window_fee_fields(
            &connection,
            &MarketWindowFeeUpdate {
                run_id: &run_id,
                window_key: &wk,
                fee_rate_live: fee_rate_live.as_deref(),
                mos: Some(clob_info.mos),
                mts: Some(&clob_info.mts),
                up_token_id_clob: clob_info.up_token_id.as_deref(),
                down_token_id_clob: clob_info.down_token_id.as_deref(),
                fee_verdict: verdict_str,
                doc_live_mismatch: clob_info.doc_live_mismatch,
            },
        );

        norm_entries.push(format!(
            "{{\"condition_id\":\"{}\",\"market_slug\":\"{}\",\
             \"fee_verdict\":\"{verdict_str}\",\"mos\":{},\"mts\":\"{}\",\
             \"doc_live_mismatch\":{},\"tick_check_050\":{}}}",
            json_escape(condition_id),
            json_escape(&raw.market_slug),
            clob_info.mos,
            json_escape(&clob_info.mts),
            clob_info.doc_live_mismatch,
            tick_check
        ));

        market_info_count += 1;
    }

    let norm_content = format!(
        "{{\"run_id\":\"{run_id}\",\"now_ms\":{now_ms},\
         \"market_info_fetched\":{market_info_count},\"fee_snapshots\":{fee_snapshot_count},\
         \"doc_live_mismatch_count\":{doc_mismatch_count},\
         \"markets\":[{}]}}",
        norm_entries.join(",")
    );
    let _ = fs::write(norm_dir.join(format!("{run_id}.json")), &norm_content);

    let fs_q = format!("SELECT COUNT(*) FROM fee_snapshots WHERE run_id = '{run_id}';");
    let mw_q = format!("SELECT COUNT(*) FROM market_windows WHERE run_id = '{run_id}';");
    let pi_q = format!("SELECT COUNT(*) FROM raw_payload_index WHERE run_id = '{run_id}';");
    let fs_count = connection.query_single_i64(&fs_q).unwrap_or(0);
    let mw_count = connection.query_single_i64(&mw_q).unwrap_or(0);
    let pi_count = connection.query_single_i64(&pi_q).unwrap_or(0);

    let _ = fs::write(
        dump_dir.join(format!("{run_id}.json")),
        format!(
            "{{\"run_id\":\"{run_id}\",\
             \"fee_snapshots\":{fs_count},\"market_windows\":{mw_count},\
             \"raw_payload_index\":{pi_count}}}"
        ),
    );

    writeln!(
        output,
        "{{\"status\":\"ok\",\"command\":\"shadow\",\"market_info_only\":true,\
         \"windows_requested\":{windows},\"market_info_fetched\":{market_info_count},\
         \"fee_snapshots\":{fs_count},\"market_windows_rows\":{mw_count},\
         \"doc_live_mismatch_count\":{doc_mismatch_count}}}",
    )?;
    Ok(ExitCode::SUCCESS)
}

fn shadow_data_only<W: Write>(windows: u32, output: &mut W) -> Result<ExitCode, CliError> {
    let config = Config::load_from_path(Path::new(CONFIG_EXAMPLE_PATH))?;

    if !live_readonly_enabled() {
        writeln!(
            output,
            "{{\"status\":\"warn\",\"command\":\"shadow\",\"data_only\":true,\
             \"windows_requested\":{windows},\"reason\":\"LIVE_READONLY_DISABLED\",\
             \"primary_reference\":\"{}\",\"volatility_feed\":\"{}\"}}",
            json_escape(&config.data.primary_reference),
            json_escape(&config.data.volatility_feed)
        )?;
        return Ok(ExitCode::SUCCESS);
    }

    writeln!(
        output,
        "{{\"status\":\"warn\",\"command\":\"shadow\",\"data_only\":true,\
         \"windows_requested\":{windows},\"live_readonly\":true,\
         \"reason\":\"FEED_CAPTURE_NOT_IMPLEMENTED\",\
         \"primary_reference\":\"{}\",\"volatility_feed\":\"{}\",\
         \"max_chainlink_age_ms\":{},\"max_cex_tick_age_ms\":{}}}",
        json_escape(&config.data.primary_reference),
        json_escape(&config.data.volatility_feed),
        config.data.max_chainlink_age_ms,
        config.data.max_cex_tick_age_ms
    )?;
    Ok(ExitCode::SUCCESS)
}

fn shadow_model_dry_run<W: Write>(windows: u32, output: &mut W) -> Result<ExitCode, CliError> {
    let config = Config::load_from_path(Path::new(CONFIG_EXAMPLE_PATH))?;

    // Use archived fixture ticks — live feed capture is not available in dry-run mode.
    let raw_ticks = offline_fixture_ticks();
    let samples: Vec<VolatilitySample> = raw_ticks.iter().map(VolatilitySample::from).collect();
    let window_end_ms = samples.last().map(|s| s.timestamp_ms).unwrap_or_default();

    let estimate = compute_volatility_estimate(
        &samples,
        window_end_ms,
        config.data.sigma_floor_per_sqrt_second,
    );

    // Fixture reference: Chainlink BTC/USD at last fixture tick price, K = fixture midpoint.
    let spot_price_usd = raw_ticks.last().map(|t| t.price_usd).unwrap_or(63_000.0);
    let strike_price_usd = 63_000.0_f64;
    let tau_seconds = 300.0_f64;
    let threshold = 0.55_f64;

    let model_input = ThresholdModelInput {
        spot_price_usd,
        strike_price_usd,
        tau_seconds,
        sigma_per_sqrt_second: estimate.sigma_used_per_sqrt_second,
        sigma_floor_per_sqrt_second: config.data.sigma_floor_per_sqrt_second,
        threshold,
    };

    match compute_p_up(&model_input) {
        Ok(model_out) => {
            let stress_passed = if model_out.stress_required {
                stress_test_p_up(&model_input, 2.0).unwrap_or(false)
            } else {
                true
            };
            let skip_reason = if model_out.stress_required && !stress_passed {
                "STRESS_TEST_FAILED"
            } else {
                "NONE"
            };
            writeln!(
                output,
                "{{\"status\":\"ok\",\"command\":\"shadow\",\"model_dry_run\":true,\
                 \"windows_requested\":{windows},\
                 \"fixture_source\":\"offline_archived_fixture\",\
                 \"tick_count\":{},\
                 \"sigma_used\":{:.8},\
                 \"sigma_floor_applied\":{},\
                 \"sigma_horizon\":{:.8},\
                 \"z_score\":{:.6},\
                 \"p_up_raw\":{:.6},\
                 \"stress_required\":{},\
                 \"stress_passed\":{},\
                 \"skip_reason\":\"{skip_reason}\"}}",
                raw_ticks.len(),
                estimate.sigma_used_per_sqrt_second,
                estimate.sigma_floor_applied,
                model_out.sigma_horizon,
                model_out.z_score,
                model_out.p_up_raw,
                model_out.stress_required,
                stress_passed,
            )?;
        }
        Err(e) => {
            writeln!(
                output,
                "{{\"status\":\"skip\",\"command\":\"shadow\",\"model_dry_run\":true,\
                 \"windows_requested\":{windows},\
                 \"skip_reason\":\"{}\"}}",
                e.as_str()
            )?;
        }
    }

    Ok(ExitCode::SUCCESS)
}

fn shadow_ev_only<W: Write>(windows: u32, output: &mut W) -> Result<ExitCode, CliError> {
    if windows == 0 {
        return Err(CliError::Usage(
            "shadow --windows must be a positive integer".to_string(),
        ));
    }

    let config = Config::load_from_path(Path::new(CONFIG_EXAMPLE_PATH))?;
    let connection = initialize_database(&config.database.path, config.database.wal)
        .map_err(|e| CliError::Usage(e.to_string()))?;
    let now_ms = unix_time_ms().map_err(|e| CliError::Usage(e.to_string()))?;
    let run_id = format!("shadow-ev-only-{now_ms}");
    let version = env!("CARGO_PKG_VERSION");

    connection
        .execute_batch(&format!(
            "INSERT INTO runs \
             (run_id, profile, mode, started_at, git_commit, config_hash, binary_version) \
             VALUES ('{run_id}', 'shadow-readonly', 'ev_only', \
             strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), 'unknown', \
             'pmx5m-v{version}', '{version}');"
        ))
        .map_err(|e| CliError::Usage(e.to_string()))?;

    let raw_dir = Path::new("artifacts/sprint_10/raw_payloads");
    let norm_dir = Path::new("artifacts/sprint_10/normalized");
    let dump_dir = Path::new("artifacts/sprint_10/sqlite_dump");
    fs::create_dir_all(raw_dir)?;
    fs::create_dir_all(norm_dir)?;
    fs::create_dir_all(dump_dir)?;

    let fixture_path = raw_dir.join("orderbook_fixture_btc5m_up.json");
    let fixture_body = fs::read_to_string(&fixture_path)?;
    let snapshot = parse_orderbook_snapshot(&fixture_body)
        .map_err(|e| CliError::Usage(format!("orderbook fixture parse failed: {e}")))?;
    let condition_id =
        crate::venue::clob_market_info::extract_json_string_field(&fixture_body, "condition_id")
            .ok_or_else(|| CliError::Usage("orderbook fixture missing condition_id".to_string()))?;

    let p_model = fixture_model_probability(&fixture_body, &config)?;
    let vwap = compute_executable_vwap(&VwapInput {
        asks: &snapshot.asks,
        order_usd: config.sizing.base_order_usd,
        min_expected_fill_ratio: config.strategy.min_expected_fill_ratio,
        max_slippage: config.strategy.max_slippage,
    })
    .map_err(|e| CliError::Usage(format!("orderbook fixture rejected: {e}")))?;

    let fee_schema = fee_schema_from_live(&fixture_body, &fixture_body);
    let fee_input = FeeModelInput::from_live_schema(
        condition_id.clone(),
        &fee_schema,
        now_ms,
        snapshot.raw_payload_hash.clone(),
    );
    let fee_per_share = compute_fee_per_share(&fee_input, vwap.executable_vwap_price)
        .map_err(|e| CliError::Usage(format!("fee fixture rejected: {e}")))?;

    let mut rejected = 0_u32;
    let mut persisted_decisions = 0_u32;
    let mut norm_rows = Vec::new();

    for index in 0..windows {
        let window_key = format!("{condition_id}:sprint10:{index:04}");
        record_book_snapshot(
            &connection,
            &book_snapshot_record(&run_id, &window_key, &condition_id, &snapshot, &config),
        )
        .map_err(|e| CliError::Usage(e.to_string()))?;

        let decision = evaluate_decision(&DecisionInput {
            window_key: window_key.clone(),
            condition_id: condition_id.clone(),
            side: DecisionSide::Up,
            p_model,
            p_ambiguous_50_50: config.strategy.default_ambiguous_50_50_probability,
            p_refund: config.strategy.default_refund_probability,
            expected_refund_per_share: 0.0,
            executable_vwap_price: vwap.executable_vwap_price,
            best_ask: vwap.best_ask,
            expected_fill_ratio: vwap.expected_fill_ratio,
            fee_per_share,
            slippage: vwap.slippage,
            latency_buffer: config.strategy.base_latency_buffer,
            model_error_buffer: config.strategy.model_error_buffer,
            settlement_ambiguity_buffer: config.strategy.settlement_ambiguity_buffer,
            order_usd: config.sizing.base_order_usd,
            module_probabilities: conflict_fixture_probabilities(p_model),
            max_conflict_spread: config.strategy.max_conflict_spread,
            min_expected_order_ev_usd: config.strategy.min_expected_order_ev_usd,
        })
        .map_err(|e| CliError::Usage(e.to_string()))?;

        if decision.reject_reason.is_some() {
            rejected += 1;
        }

        let decision_id = record_decision(
            &connection,
            &decision_record_from_output(&run_id, &decision),
        )
        .map_err(|e| CliError::Usage(e.to_string()))?;
        persisted_decisions += 1;

        if let Some(gate_name) = decision.first_failed_gate.as_deref() {
            record_risk_gate_evaluation(
                &connection,
                &RiskGateEvaluationRecord {
                    run_id: run_id.clone(),
                    decision_id: Some(decision_id),
                    window_key: decision.window_key.clone(),
                    gate_number: 1,
                    gate_name: gate_name.to_string(),
                    pass_fail: "FAIL".to_string(),
                    observed_value: format!("{:.6}", decision.conflict_spread),
                    threshold_value: format!("{:.6}", config.strategy.max_conflict_spread),
                    reject_reason: decision.reject_reason.clone(),
                    first_failed_gate: decision.first_failed_gate.clone(),
                },
            )
            .map_err(|e| CliError::Usage(e.to_string()))?;
        }

        norm_rows.push(decision_summary_json(&decision));
    }

    let decisions_q = format!("SELECT COUNT(*) FROM decisions WHERE run_id = '{run_id}';");
    let book_q = format!("SELECT COUNT(*) FROM book_snapshots WHERE run_id = '{run_id}';");
    let gate_q = format!("SELECT COUNT(*) FROM risk_gate_evaluations WHERE run_id = '{run_id}';");
    let decision_count = connection.query_single_i64(&decisions_q).unwrap_or(0);
    let book_count = connection.query_single_i64(&book_q).unwrap_or(0);
    let gate_count = connection.query_single_i64(&gate_q).unwrap_or(0);

    let normalized = format!(
        "{{\"run_id\":\"{run_id}\",\"fixture_source\":\"deterministic_archived_orderbook_like_fixture\",\
         \"windows_requested\":{windows},\"decisions\":[{}]}}",
        norm_rows.join(",")
    );
    fs::write(norm_dir.join(format!("{run_id}.json")), normalized)?;
    fs::write(
        dump_dir.join(format!("{run_id}.json")),
        format!(
            "{{\"run_id\":\"{run_id}\",\"book_snapshots\":{book_count},\
             \"decisions\":{decision_count},\"risk_gate_evaluations\":{gate_count}}}"
        ),
    )?;

    writeln!(
        output,
        "{{\"status\":\"ok\",\"command\":\"shadow\",\"ev_only\":true,\
         \"windows_requested\":{windows},\"live_orders\":false,\
         \"fixture_source\":\"deterministic_archived_orderbook_like_fixture\",\
         \"book_snapshots\":{book_count},\"decisions\":{persisted_decisions},\
         \"rejected\":{rejected},\"risk_gate_evaluations\":{gate_count}}}"
    )?;
    Ok(ExitCode::SUCCESS)
}

fn fixture_model_probability(body: &str, config: &Config) -> Result<f64, CliError> {
    let spot_price_usd = required_fixture_f64(body, "spot_price_usd")?;
    let strike_price_usd = required_fixture_f64(body, "strike_price_usd")?;
    let tau_seconds = required_fixture_f64(body, "tau_seconds")?;
    let sigma_per_sqrt_second = required_fixture_f64(body, "sigma_per_sqrt_second")?;
    let model_input = ThresholdModelInput {
        spot_price_usd,
        strike_price_usd,
        tau_seconds,
        sigma_per_sqrt_second,
        sigma_floor_per_sqrt_second: config.data.sigma_floor_per_sqrt_second,
        threshold: 0.55,
    };
    let output = compute_p_up(&model_input).map_err(|e| CliError::Usage(e.as_str().to_string()))?;
    Ok(apply_basis_probability_shrink(
        output.p_up_raw,
        config.data.basis_mid_confidence_multiplier,
    ))
}

fn required_fixture_f64(body: &str, key: &str) -> Result<f64, CliError> {
    let text = crate::venue::clob_market_info::extract_json_number_field(body, key)
        .ok_or_else(|| CliError::Usage(format!("orderbook fixture missing {key}")))?;
    text.parse::<f64>()
        .map_err(|_| CliError::Usage(format!("orderbook fixture invalid {key}")))
}

fn conflict_fixture_probabilities(p_model: f64) -> Vec<f64> {
    vec![
        p_model,
        (p_model - 0.12).clamp(0.01, 0.99),
        (p_model + 0.03).clamp(0.01, 0.99),
    ]
}

fn book_snapshot_record(
    run_id: &str,
    window_key: &str,
    condition_id: &str,
    snapshot: &OrderbookSnapshot,
    config: &Config,
) -> BookSnapshotRecord {
    let best_ask = snapshot.best_ask();
    let best_bid = snapshot.best_bid();
    let ask_depth_1c = best_ask
        .map(|ask| snapshot.ask_depth_within_price(ask + 0.01))
        .unwrap_or(0.0);
    let bid_depth_1c = best_bid
        .map(|bid| {
            snapshot
                .bids
                .iter()
                .filter(|level| level.price >= bid - 0.01)
                .map(|level| level.size)
                .sum()
        })
        .unwrap_or(0.0);

    BookSnapshotRecord {
        run_id: run_id.to_string(),
        window_key: window_key.to_string(),
        condition_id: condition_id.to_string(),
        token_id: snapshot.token_id.clone(),
        side: "UP".to_string(),
        best_bid,
        best_ask,
        bid_depth_1c,
        ask_depth_1c,
        best_ask_age_ms: Some(0),
        cancel_rate_1s: 0.0,
        replace_rate_1s: 0.0,
        spread_widening_bps_1s: 0.0,
        depth_delta_1s: 0.0,
        book_stability_score: config.strategy.book_stability_min,
        tick_size_stale: false,
        raw_payload_hash: snapshot.raw_payload_hash.clone(),
    }
}

fn decision_record_from_output(run_id: &str, decision: &DecisionOutput) -> DecisionRecord {
    DecisionRecord {
        run_id: run_id.to_string(),
        window_key: decision.window_key.clone(),
        condition_id: decision.condition_id.clone(),
        side: decision.side.as_str().to_string(),
        p_model: decision.p_model,
        p_ambiguous_50_50: decision.p_ambiguous_50_50,
        p_refund: decision.p_refund,
        binary_mass: decision.binary_mass,
        expected_payout_side: decision.expected_payout_side,
        executable_vwap_price: decision.executable_vwap_price,
        best_ask: decision.best_ask,
        expected_fill_ratio: decision.expected_fill_ratio,
        fee_per_share: decision.fee_per_share,
        slippage: decision.slippage,
        latency_buffer: decision.latency_buffer,
        model_error_buffer: decision.model_error_buffer,
        settlement_ambiguity_buffer: decision.settlement_ambiguity_buffer,
        net_ev_side_per_share: decision.net_ev_side_per_share,
        expected_order_ev: decision.expected_order_ev,
        conflict_spread: decision.conflict_spread,
        conflict_verdict: decision.conflict_verdict.as_str().to_string(),
        reject_reason: decision.reject_reason.clone(),
        first_failed_gate: decision.first_failed_gate.clone(),
    }
}

fn decision_summary_json(decision: &DecisionOutput) -> String {
    let reject_reason = decision
        .reject_reason
        .as_deref()
        .map(json_escape)
        .unwrap_or_else(|| "NONE".to_string());
    let first_failed_gate = decision
        .first_failed_gate
        .as_deref()
        .map(json_escape)
        .unwrap_or_else(|| "NONE".to_string());
    format!(
        "{{\"window_key\":\"{}\",\"condition_id\":\"{}\",\"side\":\"{}\",\
         \"p_model\":{:.6},\"p_ambiguous_50_50\":{:.6},\"p_refund\":{:.6},\
         \"expected_payout_side\":{:.6},\"executable_vwap_price\":{:.6},\
         \"best_ask\":{:.6},\"expected_fill_ratio\":{:.6},\"fee_per_share\":{:.6},\
         \"slippage\":{:.6},\"latency_buffer\":{:.6},\"model_error_buffer\":{:.6},\
         \"settlement_ambiguity_buffer\":{:.6},\"net_ev_side_per_share\":{:.6},\
         \"expected_order_ev\":{:.6},\"conflict_spread\":{:.6},\
         \"conflict_verdict\":\"{}\",\"reject_reason\":\"{}\",\
         \"first_failed_gate\":\"{}\"}}",
        json_escape(&decision.window_key),
        json_escape(&decision.condition_id),
        decision.side.as_str(),
        decision.p_model,
        decision.p_ambiguous_50_50,
        decision.p_refund,
        decision.expected_payout_side,
        decision.executable_vwap_price,
        decision.best_ask,
        decision.expected_fill_ratio,
        decision.fee_per_share,
        decision.slippage,
        decision.latency_buffer,
        decision.model_error_buffer,
        decision.settlement_ambiguity_buffer,
        decision.net_ev_side_per_share,
        decision.expected_order_ev,
        decision.conflict_spread,
        decision.conflict_verdict.as_str(),
        reject_reason,
        first_failed_gate
    )
}

fn run_command<W: Write>(args: &[String], output: &mut W) -> Result<ExitCode, CliError> {
    let stop_file = StopTradingFile::default_path();
    if let Some(block) = first_run_block(&stop_file) {
        match block {
            RunBlock::StopTradingPresent { path } => {
                writeln!(
                    output,
                    "{{\"status\":\"halted\",\"command\":\"run\",\"reason\":\"STOP_TRADING_FILE_PRESENT\",\
                     \"path\":\"{}\",\"live_orders\":false}}",
                    json_escape(&path.display().to_string())
                )?;
                return Ok(ExitCode::from(1));
            }
        }
    }

    match option_value(args, "--profile") {
        Some("canary") => future_stub("run", 18, output),
        Some(profile) => Err(CliError::Usage(format!(
            "unsupported run profile before Sprint 18: {profile}"
        ))),
        None => Err(CliError::Usage(
            "run requires --profile canary before its scheduled implementation".to_string(),
        )),
    }
}

fn panic_command<W: Write>(args: &[String], output: &mut W) -> Result<ExitCode, CliError> {
    if !has_flag(args, "--dry-run") {
        return future_stub("panic", 16, output);
    }

    let stop_file = StopTradingFile::default_path();
    write_stop_trading_with_audit(None, &stop_file, "PANIC_DRY_RUN", true)?;
    writeln!(
        output,
        "{{\"status\":\"halted\",\"command\":\"panic\",\"dry_run\":true,\
         \"stop_trading_file\":\"{}\",\"cancel_attempted\":false,\"secrets_logged\":false}}",
        json_escape(&stop_file.path().display().to_string())
    )?;
    Ok(ExitCode::SUCCESS)
}

fn reconcile_command<W: Write>(args: &[String], output: &mut W) -> Result<ExitCode, CliError> {
    if !has_flag(args, "--today") {
        return Err(CliError::Usage(
            "reconcile requires --today before its scheduled implementation".to_string(),
        ));
    }
    future_stub("reconcile", 15, output)
}

fn report_command<W: Write>(args: &[String], output: &mut W) -> Result<ExitCode, CliError> {
    if !has_flag(args, "--today") {
        return Err(CliError::Usage(
            "report requires --today before its scheduled implementation".to_string(),
        ));
    }

    match option_value(args, "--format") {
        Some("csv") | Some("markdown") => future_stub("report", 16, output),
        Some(format) => Err(CliError::Usage(format!(
            "unsupported report format: {format}"
        ))),
        None => Err(CliError::Usage(
            "report requires --format csv or --format markdown".to_string(),
        )),
    }
}

fn export_ledger_command<W: Write>(args: &[String], output: &mut W) -> Result<ExitCode, CliError> {
    if option_value(args, "--date").is_none() {
        return Err(CliError::Usage(
            "export-ledger requires --date YYYY-MM-DD before its scheduled implementation"
                .to_string(),
        ));
    }
    future_stub("export-ledger", 15, output)
}

fn future_stub<W: Write>(
    command: &str,
    scheduled_sprint: u8,
    output: &mut W,
) -> Result<ExitCode, CliError> {
    writeln!(
        output,
        "{{\"status\":\"not_implemented\",\"command\":\"{}\",\"scheduled_sprint\":{},\"live_orders\":false,\"reason\":\"SAFE_STUB_ONLY\"}}",
        json_escape(command),
        scheduled_sprint
    )?;
    Ok(ExitCode::from(2))
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|arg| arg == flag)
}

fn option_value<'a>(args: &'a [String], option: &str) -> Option<&'a str> {
    args.windows(2).find_map(|window| {
        if window[0] == option {
            Some(window[1].as_str())
        } else {
            None
        }
    })
}

fn configured_i64(name: &str) -> Option<i64> {
    std::env::var(name)
        .ok()
        .and_then(|value| value.parse::<i64>().ok())
}

fn live_readonly_enabled() -> bool {
    std::env::var("PMX5M_LIVE_READONLY").ok().as_deref() == Some("1")
}

fn check_to_json(check: &crate::time::clock_skew_guard::TimeCheck) -> String {
    time_check_json(
        check.name,
        check.status.as_str(),
        check.reason,
        check.observed_ms,
        check.threshold_ms,
    )
}

fn time_check_json(
    name: &str,
    status: &str,
    reason: &str,
    observed_ms: Option<i64>,
    threshold_ms: Option<i64>,
) -> String {
    format!(
        "{{\"name\":\"{}\",\"status\":\"{}\",\"reason\":\"{}\",\
         \"observed_ms\":{},\"threshold_ms\":{}}}",
        json_escape(name),
        json_escape(status),
        json_escape(reason),
        optional_i64_json(observed_ms),
        optional_i64_json(threshold_ms)
    )
}

fn optional_i64_json(value: Option<i64>) -> String {
    match value {
        Some(value) => value.to_string(),
        None => "null".to_string(),
    }
}

fn json_escape(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '"' => escaped.push_str("\\\""),
            '\\' => escaped.push_str("\\\\"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            other => escaped.push(other),
        }
    }
    escaped
}
