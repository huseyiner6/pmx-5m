use crate::config::{Config, ConfigError};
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
    Usage(String),
}

impl CliError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Io(_) => "IO_ERROR",
            Self::Config(_) => "CONFIG_ERROR",
            Self::Usage(_) => "USAGE_ERROR",
        }
    }

    pub fn safe_message(&self) -> String {
        match self {
            Self::Io(error) => format!("I/O failure: {error}"),
            Self::Config(error) => error.to_string(),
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
        "panic" => future_stub("panic", 16, output),
        "reconcile" => reconcile_command(&args[1..], output),
        "report" => report_command(&args[1..], output),
        "export-ledger" => export_ledger_command(&args[1..], output),
        other => Err(CliError::Usage(format!("unknown command: {other}"))),
    }
}

pub fn help_text() -> String {
    let commands = REQUIRED_COMMANDS.join("\n  ");
    format!(
        "PMX-5M strict live execution engine\n\nUsage:\n  pmx5m <COMMAND> [OPTIONS]\n\nCommands:\n  {commands}\n\nSprint 1 implemented commands:\n  pmx5m setup --dry-run\n  pmx5m doctor --offline\n\nFuture command stubs are exposed for contract compatibility and return structured NOT_IMPLEMENTED responses.\n"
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
    if !has_flag(args, "--offline") {
        return future_stub("doctor", 2, output);
    }

    let config_result = Config::load_from_path(Path::new(CONFIG_EXAMPLE_PATH));
    match config_result {
        Ok(config) => {
            let db_path = json_escape(&config.database.path.display().to_string());
            writeln!(
                output,
                "{{\"status\":\"fail\",\"command\":\"doctor\",\"offline\":true,\"checks\":[\
                 {{\"name\":\"config\",\"status\":\"pass\",\"source\":\"config.example.toml\"}},\
                 {{\"name\":\"sqlite_config\",\"status\":\"pass\",\"path\":\"{db_path}\",\"wal\":{}}},\
                 {{\"name\":\"key_manager\",\"status\":\"fail\",\"reason\":\"NOT_IMPLEMENTED_UNTIL_SPRINT_2\"}},\
                 {{\"name\":\"time_authority\",\"status\":\"fail\",\"reason\":\"NOT_IMPLEMENTED_UNTIL_SPRINT_3\"}},\
                 {{\"name\":\"venue_readonly\",\"status\":\"fail\",\"reason\":\"NOT_IMPLEMENTED_UNTIL_SPRINT_4\"}}\
                 ],\"panic\":false,\"secrets_logged\":false}}",
                config.database.wal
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

fn shadow_command<W: Write>(args: &[String], output: &mut W) -> Result<ExitCode, CliError> {
    if option_value(args, "--windows").is_none() {
        return Err(CliError::Usage(
            "shadow requires --windows before its scheduled implementation".to_string(),
        ));
    }
    future_stub("shadow", 5, output)
}

fn run_command<W: Write>(args: &[String], output: &mut W) -> Result<ExitCode, CliError> {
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
