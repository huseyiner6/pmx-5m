use crate::state::sqlite::{SqliteConnection, SqliteError};
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SprintStatus {
    NotStarted,
    InProgress,
    Passed,
    Failed,
    Blocked,
}

impl SprintStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::NotStarted => "NOT_STARTED",
            Self::InProgress => "IN_PROGRESS",
            Self::Passed => "PASSED",
            Self::Failed => "FAILED",
            Self::Blocked => "BLOCKED",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SprintCursor {
    pub current_sprint: u8,
    pub last_closed_sprint: u8,
    pub last_closed_commit: String,
    pub sprint_status: SprintStatus,
    pub next_required_sprint: u8,
    pub blocked_reason: String,
    pub blocked_evidence_file: String,
}

#[derive(Debug)]
pub enum RepositoryError {
    Sqlite(SqliteError),
    InvalidSprintCursor(String),
}

impl fmt::Display for RepositoryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sqlite(error) => write!(formatter, "{error}"),
            Self::InvalidSprintCursor(message) => {
                write!(formatter, "invalid sprint cursor: {message}")
            }
        }
    }
}

impl std::error::Error for RepositoryError {}

impl From<SqliteError> for RepositoryError {
    fn from(value: SqliteError) -> Self {
        Self::Sqlite(value)
    }
}

impl SprintCursor {
    pub fn initial_sprint_1() -> Self {
        Self {
            current_sprint: 1,
            last_closed_sprint: 0,
            last_closed_commit: "NONE".to_string(),
            sprint_status: SprintStatus::InProgress,
            next_required_sprint: 1,
            blocked_reason: "NONE".to_string(),
            blocked_evidence_file: "NONE".to_string(),
        }
    }

    pub fn passed_sprint_1(commit_hash: &str) -> Result<Self, RepositoryError> {
        if commit_hash.is_empty() || commit_hash == "NONE" {
            return Err(RepositoryError::InvalidSprintCursor(
                "passed sprint requires a concrete commit hash".to_string(),
            ));
        }
        Ok(Self {
            current_sprint: 1,
            last_closed_sprint: 1,
            last_closed_commit: commit_hash.to_string(),
            sprint_status: SprintStatus::Passed,
            next_required_sprint: 2,
            blocked_reason: "NONE".to_string(),
            blocked_evidence_file: "NONE".to_string(),
        })
    }

    pub fn failed_sprint_1(reason: &str) -> Self {
        Self {
            current_sprint: 1,
            last_closed_sprint: 0,
            last_closed_commit: "NONE".to_string(),
            sprint_status: SprintStatus::Failed,
            next_required_sprint: 1,
            blocked_reason: reason.to_string(),
            blocked_evidence_file: "NONE".to_string(),
        }
    }

    pub fn validate_sprint_1(&self) -> Result<(), RepositoryError> {
        if self.current_sprint != 1 {
            return Err(RepositoryError::InvalidSprintCursor(
                "Sprint 1 may not open an unscheduled sprint number".to_string(),
            ));
        }

        match self.sprint_status {
            SprintStatus::Passed if self.next_required_sprint != 2 => {
                Err(RepositoryError::InvalidSprintCursor(
                    "passed Sprint 1 must advance next_required_sprint to 2".to_string(),
                ))
            }
            SprintStatus::Failed if self.next_required_sprint != 1 => {
                Err(RepositoryError::InvalidSprintCursor(
                    "failed Sprint 1 must keep next_required_sprint at 1".to_string(),
                ))
            }
            SprintStatus::Blocked if self.next_required_sprint != 1 => {
                Err(RepositoryError::InvalidSprintCursor(
                    "blocked Sprint 1 must not open a future sprint".to_string(),
                ))
            }
            _ => Ok(()),
        }
    }

    pub fn to_cursor_file(&self) -> String {
        format!(
            "current_sprint: {}\nlast_closed_sprint: {}\nlast_closed_commit: {}\nsprint_status: {}\nnext_required_sprint: {}\nblocked_reason: {}\nblocked_evidence_file: {}\n",
            self.current_sprint,
            self.last_closed_sprint,
            self.last_closed_commit,
            self.sprint_status.as_str(),
            self.next_required_sprint,
            self.blocked_reason,
            self.blocked_evidence_file
        )
    }
}

pub fn record_sprint_cursor(
    connection: &SqliteConnection,
    cursor: &SprintCursor,
) -> Result<(), RepositoryError> {
    cursor.validate_sprint_1()?;
    let sql = format!(
        "INSERT INTO sprint_cursor_history \
         (current_sprint, last_closed_sprint, last_closed_commit, sprint_status, \
         next_required_sprint, blocked_reason, blocked_evidence_file) VALUES \
         ({}, {}, {}, {}, {}, {}, {});",
        cursor.current_sprint,
        cursor.last_closed_sprint,
        sql_quote(&cursor.last_closed_commit),
        sql_quote(cursor.sprint_status.as_str()),
        cursor.next_required_sprint,
        sql_quote(&cursor.blocked_reason),
        sql_quote(&cursor.blocked_evidence_file)
    );
    connection.execute_batch(&sql)?;
    Ok(())
}

fn sql_quote(value: &str) -> String {
    let mut quoted = String::with_capacity(value.len() + 2);
    quoted.push('\'');
    for character in value.chars() {
        if character == '\'' {
            quoted.push_str("''");
        } else {
            quoted.push(character);
        }
    }
    quoted.push('\'');
    quoted
}
