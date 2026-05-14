use crate::config::{Config, ConfigError};
use crate::execution::rate_limited_client::{CurlTransport, RateLimitedClient};
use crate::risk::kill_switch::{
    first_run_block, write_stop_trading_with_audit, KillSwitchError, RunBlock, StopTradingFile,
};
use crate::time::clock_skew_guard::{
    aggregate_time_report, evaluate_http_date_offset, evaluate_ntp, evaluate_server_offset,
    ClockSkewThresholds, TimeCheckStatus,
};
use crate::time::monotonic_clock::{MonotonicClock, SystemMonotonicClock};
use crate::time::ntp_monitor::NtpMonitor;
use crate::venue::market_discovery::discover_candidates;
use crate::venue::market_rules::{MarketRules, MarketVerdict};
use crate::venue::polymarket_client::{PolymarketClientError, PolymarketReadonlyClient};
use crate::venue::raw_endpoint::RawEndpointClient;
use crate::venue::server_time::unix_time_ms;
use crate::wallet::key_manager::{KeyManager, KeyManagerError};
use crate::wallet::signer_health::SignerHealthReport;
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
        "PMX-5M strict live execution engine\n\nUsage:\n  pmx5m <COMMAND> [OPTIONS]\n\nCommands:\n  {commands}\n\nImplemented commands:\n  pmx5m setup --dry-run\n  pmx5m doctor --offline\n  pmx5m doctor --secrets-check\n  pmx5m doctor --time\n  pmx5m doctor --venue-readonly\n  pmx5m latency-probe --time-only\n  pmx5m panic --dry-run\n\nFuture command stubs are exposed for contract compatibility and return structured NOT_IMPLEMENTED responses.\n"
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

    future_stub("shadow", 17, output)
}

fn shadow_discover_only<W: Write>(windows: u32, output: &mut W) -> Result<ExitCode, CliError> {
    if std::env::var("PMX5M_LIVE_READONLY").ok().as_deref() != Some("1") {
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

    let clock = SystemMonotonicClock::start();
    let now_ms = unix_time_ms().map_err(|e| CliError::Usage(e.to_string()))?;

    let raw_client = RawEndpointClient::new(
        config.venue.clob_base_url.clone(),
        RateLimitedClient::new(CurlTransport, 2),
    );

    let results = discover_candidates(&raw_client, &rules, &clock, now_ms, windows)
        .map_err(|e| CliError::Usage(e.to_string()))?;

    let valid_count = results
        .iter()
        .filter(|r| matches!(r.verdict, MarketVerdict::ValidTradableCandidate { .. }))
        .count();
    let rejected_count = results.len() - valid_count;

    writeln!(
        output,
        "{{\"status\":\"ok\",\"command\":\"shadow\",\"discover_only\":true,\
         \"windows_requested\":{windows},\"candidates_fetched\":{},\
         \"valid\":{valid_count},\"rejected\":{rejected_count}}}",
        results.len()
    )?;
    Ok(ExitCode::SUCCESS)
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
