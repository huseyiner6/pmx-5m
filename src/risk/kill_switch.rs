use crate::state::repositories::{record_stop_trading_event, RepositoryError};
use crate::state::sqlite::SqliteConnection;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const STOP_TRADING_FILE: &str = "STOP_TRADING";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StopTradingFile {
    path: PathBuf,
}

impl StopTradingFile {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn default_path() -> Self {
        Self::new(PathBuf::from(STOP_TRADING_FILE))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn exists(&self) -> bool {
        self.path.exists()
    }

    pub fn write(&self, reason: &str, dry_run: bool) -> Result<(), KillSwitchError> {
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(&self.path)
            .map_err(KillSwitchError::Io)?;

        let timestamp_ms = unix_timestamp_ms()?;
        writeln!(file, "status=STOP_TRADING").map_err(KillSwitchError::Io)?;
        writeln!(file, "reason={reason}").map_err(KillSwitchError::Io)?;
        writeln!(file, "dry_run={dry_run}").map_err(KillSwitchError::Io)?;
        writeln!(file, "created_at_ms={timestamp_ms}").map_err(KillSwitchError::Io)?;
        Ok(())
    }

    pub fn remove_for_test(&self) -> Result<(), KillSwitchError> {
        match fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(KillSwitchError::Io(error)),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RunBlock {
    StopTradingPresent { path: PathBuf },
}

pub fn first_run_block(stop_file: &StopTradingFile) -> Option<RunBlock> {
    if stop_file.exists() {
        Some(RunBlock::StopTradingPresent {
            path: stop_file.path().to_path_buf(),
        })
    } else {
        None
    }
}

pub fn write_stop_trading_with_audit(
    connection: Option<&SqliteConnection>,
    stop_file: &StopTradingFile,
    reason: &str,
    dry_run: bool,
) -> Result<(), KillSwitchError> {
    stop_file.write(reason, dry_run)?;
    if let Some(connection) = connection {
        record_stop_trading_event(connection, reason, dry_run)
            .map_err(KillSwitchError::Repository)?;
    }
    Ok(())
}

#[derive(Debug)]
pub enum KillSwitchError {
    Io(io::Error),
    Repository(RepositoryError),
    TimeUnavailable,
}

impl fmt::Display for KillSwitchError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "STOP_TRADING file I/O failed: {error}"),
            Self::Repository(error) => write!(formatter, "STOP_TRADING audit failed: {error}"),
            Self::TimeUnavailable => write!(formatter, "system time unavailable for STOP_TRADING"),
        }
    }
}

impl std::error::Error for KillSwitchError {}

fn unix_timestamp_ms() -> Result<u128, KillSwitchError> {
    let duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| KillSwitchError::TimeUnavailable)?;
    Ok(duration.as_millis())
}
