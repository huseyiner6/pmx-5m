use std::ffi::{CStr, CString};
use std::fmt;
use std::os::raw::{c_char, c_int, c_void};
use std::path::Path;
use std::ptr;

const SQLITE_OK: c_int = 0;
const SQLITE_ROW: c_int = 100;
const SQLITE_DONE: c_int = 101;

#[repr(C)]
struct sqlite3 {
    _private: [u8; 0],
}

#[repr(C)]
struct sqlite3_stmt {
    _private: [u8; 0],
}

#[link(name = "sqlite3")]
extern "C" {
    fn sqlite3_open(filename: *const c_char, pp_db: *mut *mut sqlite3) -> c_int;
    fn sqlite3_close(db: *mut sqlite3) -> c_int;
    fn sqlite3_errmsg(db: *mut sqlite3) -> *const c_char;
    fn sqlite3_exec(
        db: *mut sqlite3,
        sql: *const c_char,
        callback: Option<
            unsafe extern "C" fn(*mut c_void, c_int, *mut *mut c_char, *mut *mut c_char) -> c_int,
        >,
        arg: *mut c_void,
        errmsg: *mut *mut c_char,
    ) -> c_int;
    fn sqlite3_free(ptr: *mut c_void);
    fn sqlite3_prepare_v2(
        db: *mut sqlite3,
        sql: *const c_char,
        n_byte: c_int,
        pp_stmt: *mut *mut sqlite3_stmt,
        pz_tail: *mut *const c_char,
    ) -> c_int;
    fn sqlite3_step(stmt: *mut sqlite3_stmt) -> c_int;
    fn sqlite3_finalize(stmt: *mut sqlite3_stmt) -> c_int;
    fn sqlite3_column_text(stmt: *mut sqlite3_stmt, column: c_int) -> *const c_char;
    fn sqlite3_column_int64(stmt: *mut sqlite3_stmt, column: c_int) -> i64;
}

#[derive(Debug)]
pub enum SqliteError {
    InvalidCString { context: &'static str },
    Open { message: String },
    Execute { message: String },
    Prepare { message: String },
    Step { message: String },
    MissingRow { query: String },
    NullColumn { query: String, column: i32 },
    UnsafeIdentifier { identifier: String },
    WalNotEnabled { observed_mode: String },
}

impl fmt::Display for SqliteError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidCString { context } => write!(formatter, "invalid C string for {context}"),
            Self::Open { message } => write!(formatter, "sqlite open failed: {message}"),
            Self::Execute { message } => write!(formatter, "sqlite execute failed: {message}"),
            Self::Prepare { message } => write!(formatter, "sqlite prepare failed: {message}"),
            Self::Step { message } => write!(formatter, "sqlite step failed: {message}"),
            Self::MissingRow { query } => {
                write!(formatter, "sqlite query returned no rows: {query}")
            }
            Self::NullColumn { query, column } => {
                write!(
                    formatter,
                    "sqlite query returned null column {column}: {query}"
                )
            }
            Self::UnsafeIdentifier { identifier } => {
                write!(formatter, "unsafe sqlite identifier rejected: {identifier}")
            }
            Self::WalNotEnabled { observed_mode } => {
                write!(
                    formatter,
                    "sqlite WAL was requested but journal_mode={observed_mode}"
                )
            }
        }
    }
}

impl std::error::Error for SqliteError {}

pub struct SqliteConnection {
    raw: *mut sqlite3,
}

impl SqliteConnection {
    pub fn open(path: &Path) -> Result<Self, SqliteError> {
        let path_text = path.to_string_lossy().into_owned();
        let c_path = CString::new(path_text).map_err(|_| SqliteError::InvalidCString {
            context: "database path",
        })?;
        let mut db: *mut sqlite3 = ptr::null_mut();
        let result = unsafe { sqlite3_open(c_path.as_ptr(), &mut db) };
        if result != SQLITE_OK {
            let message = unsafe { sqlite_error_message(db) };
            if !db.is_null() {
                unsafe {
                    sqlite3_close(db);
                }
            }
            return Err(SqliteError::Open { message });
        }
        Ok(Self { raw: db })
    }

    pub fn execute_batch(&self, sql: &str) -> Result<(), SqliteError> {
        let c_sql = CString::new(sql).map_err(|_| SqliteError::InvalidCString {
            context: "sql batch",
        })?;
        let mut error_message: *mut c_char = ptr::null_mut();
        let result = unsafe {
            sqlite3_exec(
                self.raw,
                c_sql.as_ptr(),
                None,
                ptr::null_mut(),
                &mut error_message,
            )
        };

        if result == SQLITE_OK {
            return Ok(());
        }

        let message = if error_message.is_null() {
            unsafe { sqlite_error_message(self.raw) }
        } else {
            let text = unsafe { CStr::from_ptr(error_message).to_string_lossy().into_owned() };
            unsafe {
                sqlite3_free(error_message.cast::<c_void>());
            }
            text
        };

        Err(SqliteError::Execute { message })
    }

    pub fn apply_migration_0001(&self) -> Result<(), SqliteError> {
        self.execute_batch(migration_0001_sql())
    }

    pub fn apply_migration_0002(&self) -> Result<(), SqliteError> {
        self.execute_batch(migration_0002_sql())
    }

    pub fn apply_migration_0003(&self) -> Result<(), SqliteError> {
        self.execute_batch(migration_0003_sql())
    }

    pub fn apply_migration_0004(&self) -> Result<(), SqliteError> {
        let count = self.query_single_i64(
            "SELECT COUNT(*) FROM schema_migrations WHERE version = '0004_fee_snapshots';",
        )?;
        if count > 0 {
            return Ok(());
        }
        self.execute_batch(migration_0004_sql())
    }

    pub fn apply_migration_0005(&self) -> Result<(), SqliteError> {
        let count = self.query_single_i64(
            "SELECT COUNT(*) FROM schema_migrations WHERE version = '0005_reference_snapshots';",
        )?;
        if count > 0 {
            return Ok(());
        }
        self.execute_batch(migration_0005_sql())
    }

    pub fn apply_migration_0006(&self) -> Result<(), SqliteError> {
        let count = self.query_single_i64(
            "SELECT COUNT(*) FROM schema_migrations WHERE version = '0006_sprint10_ev';",
        )?;
        if count > 0 {
            return Ok(());
        }
        self.execute_batch(migration_0006_sql())
    }

    pub fn apply_all_migrations(&self) -> Result<(), SqliteError> {
        self.apply_migration_0001()?;
        self.apply_migration_0002()?;
        self.apply_migration_0003()?;
        self.apply_migration_0004()?;
        self.apply_migration_0005()?;
        self.apply_migration_0006()
    }

    pub fn enable_wal(&self) -> Result<(), SqliteError> {
        let _observed = self.query_single_text("PRAGMA journal_mode = WAL;")?;
        let journal_mode = self.journal_mode()?;
        if journal_mode.eq_ignore_ascii_case("wal") {
            Ok(())
        } else {
            Err(SqliteError::WalNotEnabled {
                observed_mode: journal_mode,
            })
        }
    }

    pub fn journal_mode(&self) -> Result<String, SqliteError> {
        self.query_single_text("PRAGMA journal_mode;")
    }

    pub fn table_exists(&self, table_name: &str) -> Result<bool, SqliteError> {
        if !is_safe_identifier(table_name) {
            return Err(SqliteError::UnsafeIdentifier {
                identifier: table_name.to_string(),
            });
        }
        let query = format!(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = '{}';",
            table_name
        );
        Ok(self.query_single_i64(&query)? == 1)
    }

    pub fn query_single_text(&self, query: &str) -> Result<String, SqliteError> {
        let statement = Statement::prepare(self.raw, query)?;
        let step_result = unsafe { sqlite3_step(statement.raw) };
        match step_result {
            SQLITE_ROW => {
                let value = unsafe { sqlite3_column_text(statement.raw, 0) };
                if value.is_null() {
                    return Err(SqliteError::NullColumn {
                        query: query.to_string(),
                        column: 0,
                    });
                }
                Ok(unsafe { CStr::from_ptr(value).to_string_lossy().into_owned() })
            }
            SQLITE_DONE => Err(SqliteError::MissingRow {
                query: query.to_string(),
            }),
            _ => Err(SqliteError::Step {
                message: unsafe { sqlite_error_message(self.raw) },
            }),
        }
    }

    pub fn query_single_i64(&self, query: &str) -> Result<i64, SqliteError> {
        let statement = Statement::prepare(self.raw, query)?;
        let step_result = unsafe { sqlite3_step(statement.raw) };
        match step_result {
            SQLITE_ROW => Ok(unsafe { sqlite3_column_int64(statement.raw, 0) }),
            SQLITE_DONE => Err(SqliteError::MissingRow {
                query: query.to_string(),
            }),
            _ => Err(SqliteError::Step {
                message: unsafe { sqlite_error_message(self.raw) },
            }),
        }
    }
}

impl Drop for SqliteConnection {
    fn drop(&mut self) {
        if !self.raw.is_null() {
            unsafe {
                sqlite3_close(self.raw);
            }
        }
    }
}

struct Statement {
    raw: *mut sqlite3_stmt,
}

impl Statement {
    fn prepare(db: *mut sqlite3, query: &str) -> Result<Self, SqliteError> {
        let c_query = CString::new(query).map_err(|_| SqliteError::InvalidCString {
            context: "sql query",
        })?;
        let mut statement: *mut sqlite3_stmt = ptr::null_mut();
        let result = unsafe {
            sqlite3_prepare_v2(db, c_query.as_ptr(), -1, &mut statement, ptr::null_mut())
        };
        if result != SQLITE_OK {
            return Err(SqliteError::Prepare {
                message: unsafe { sqlite_error_message(db) },
            });
        }
        Ok(Self { raw: statement })
    }
}

impl Drop for Statement {
    fn drop(&mut self) {
        if !self.raw.is_null() {
            unsafe {
                sqlite3_finalize(self.raw);
            }
        }
    }
}

pub fn initialize_database(path: &Path, wal: bool) -> Result<SqliteConnection, SqliteError> {
    let connection = SqliteConnection::open(path)?;
    connection.apply_all_migrations()?;
    if wal {
        connection.enable_wal()?;
    }
    Ok(connection)
}

pub fn migration_0001_sql() -> &'static str {
    include_str!("../../migrations/0001_init.sql")
}

pub fn migration_0002_sql() -> &'static str {
    include_str!("../../migrations/0002_security.sql")
}

pub fn migration_0003_sql() -> &'static str {
    include_str!("../../migrations/0003_market_discovery.sql")
}

pub fn migration_0004_sql() -> &'static str {
    include_str!("../../migrations/0004_fee_snapshots.sql")
}

pub fn migration_0005_sql() -> &'static str {
    include_str!("../../migrations/0005_reference_snapshots.sql")
}

pub fn migration_0006_sql() -> &'static str {
    include_str!("../../migrations/0006_sprint10_ev.sql")
}

fn is_safe_identifier(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_')
}

unsafe fn sqlite_error_message(db: *mut sqlite3) -> String {
    if db.is_null() {
        return "sqlite handle unavailable".to_string();
    }
    let message = sqlite3_errmsg(db);
    if message.is_null() {
        "sqlite error message unavailable".to_string()
    } else {
        CStr::from_ptr(message).to_string_lossy().into_owned()
    }
}
