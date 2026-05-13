use crate::config::{Config, ConfigError};
use crate::risk::kill_switch::{
    first_run_block, write_stop_trading_with_audit, KillSwitchError, RunBlock, StopTradingFile,
};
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
    Usage(String),
}

impl CliError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Io(_) => "IO_ERROR",
            Self::Config(_) => "CONFIG_ERROR",
            Self::KeyManager(error) => error.code(),
            Self::KillSwitch(_) => "KILL_SWITCH_ERROR",
            Self::Usage(_) => "USAGE_ERROR",
        }
    }

    pub fn safe_message(&self) -> String {
        match self {
            Self::Io(error) => format!("I/O failure: {error}"),
            Self::Config(error) => error.to_string(),
            Self::KeyManager(error) => error.safe_message().to_string(),
            Self::KillSwitch(error) => error.to_string(),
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
        "latency-probe" => future_stub("latency-probe", 3, output),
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
        "PMX-5M strict live execution engine\n\nUsage:\n  pmx5m <COMMAND> [OPTIONS]\n\nCommands:\n  {commands}\n\nImplemented commands:\n  pmx5m setup --dry-run\n  pmx5m doctor --offline\n  pmx5m doctor --secrets-check\n  pmx5m panic --dry-run\n\nFuture command stubs are exposed for contract compatibility and return structured NOT_IMPLEMENTED responses.\n"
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
                 {{\"name\":\"time_authority\",\"status\":\"fail\",\"reason\":\"NOT_IMPLEMENTED_UNTIL_SPRINT_3\"}},\
                 {{\"name\":\"venue_readonly\",\"status\":\"fail\",\"reason\":\"NOT_IMPLEMENTED_UNTIL_SPRINT_4\"}}\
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
    if option_value(args, "--windows").is_none() {
        return Err(CliError::Usage(
            "shadow requires --windows before its scheduled implementation".to_string(),
        ));
    }
    future_stub("shadow", 5, output)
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
