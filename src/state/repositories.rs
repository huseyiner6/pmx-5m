use crate::data::reference_snapshot::ReferenceSnapshotRecord;
use crate::state::sqlite::{SqliteConnection, SqliteError};
use crate::time::exchange_time::ClockSample;
use std::fmt;
use std::path::Path;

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
    UnsafeReportValue(String),
    ArtifactMissing(String),
}

impl fmt::Display for RepositoryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sqlite(error) => write!(formatter, "{error}"),
            Self::InvalidSprintCursor(message) => {
                write!(formatter, "invalid sprint cursor: {message}")
            }
            Self::UnsafeReportValue(message) => write!(formatter, "unsafe report value: {message}"),
            Self::ArtifactMissing(path) => {
                write!(formatter, "artifact file does not exist: {path}")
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

pub fn record_stop_trading_event(
    connection: &SqliteConnection,
    reason: &str,
    dry_run: bool,
) -> Result<(), RepositoryError> {
    let dry_run_value = if dry_run { 1 } else { 0 };
    let sql = format!(
        "INSERT INTO stop_trading_events (reason, dry_run) VALUES ({}, {dry_run_value});",
        sql_quote(reason)
    );
    connection.execute_batch(&sql)?;
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WalletSnapshotRecord {
    pub run_id: String,
    pub wallet_address: String,
    pub p_usd_balance: String,
    pub native_balance: String,
    pub unresolved_position_value: String,
    pub manual_delta_detected: bool,
    pub timestamp_ms: i64,
    pub raw_payload_hash: String,
}

impl WalletSnapshotRecord {
    pub fn to_secret_safe_json(&self) -> Result<String, RepositoryError> {
        ensure_secret_safe("wallet_address", &self.wallet_address)?;
        ensure_secret_safe("p_usd_balance", &self.p_usd_balance)?;
        ensure_secret_safe("native_balance", &self.native_balance)?;
        ensure_secret_safe("unresolved_position_value", &self.unresolved_position_value)?;
        ensure_secret_safe("raw_payload_hash", &self.raw_payload_hash)?;

        Ok(format!(
            "{{\"run_id\":\"{}\",\"wallet_address\":\"{}\",\"p_usd_balance\":\"{}\",\
             \"native_balance\":\"{}\",\"unresolved_position_value\":\"{}\",\
             \"manual_delta_detected\":{},\"timestamp_ms\":{},\"raw_payload_hash\":\"{}\"}}",
            json_escape(&self.run_id),
            json_escape(&self.wallet_address),
            json_escape(&self.p_usd_balance),
            json_escape(&self.native_balance),
            json_escape(&self.unresolved_position_value),
            self.manual_delta_detected,
            self.timestamp_ms,
            json_escape(&self.raw_payload_hash)
        ))
    }
}

pub fn record_wallet_snapshot(
    connection: &SqliteConnection,
    snapshot: &WalletSnapshotRecord,
) -> Result<(), RepositoryError> {
    let manual_delta = if snapshot.manual_delta_detected { 1 } else { 0 };
    let sql = format!(
        "INSERT INTO wallet_snapshots \
         (run_id, wallet_address, p_usd_balance, native_balance, unresolved_position_value, \
         manual_delta_detected, timestamp_ms, raw_payload_hash) VALUES \
         ({}, {}, {}, {}, {}, {manual_delta}, {}, {});",
        sql_quote(&snapshot.run_id),
        sql_quote(&snapshot.wallet_address),
        sql_quote(&snapshot.p_usd_balance),
        sql_quote(&snapshot.native_balance),
        sql_quote(&snapshot.unresolved_position_value),
        snapshot.timestamp_ms,
        sql_quote(&snapshot.raw_payload_hash)
    );
    connection.execute_batch(&sql)?;
    Ok(())
}

pub fn record_clock_sample(
    connection: &SqliteConnection,
    sample: &ClockSample,
) -> Result<(), RepositoryError> {
    let sql = format!(
        "INSERT INTO clock_samples \
         (run_id, os_time_ms, polymarket_server_time_ms, http_date_time_ms, \
         exchange_offset_ms, ntp_sync_status) VALUES \
         ({}, {}, {}, {}, {}, {});",
        sql_quote(&sample.run_id),
        sample.os_time_ms,
        sql_optional_i64(sample.polymarket_server_time_ms),
        sql_optional_i64(sample.http_date_time_ms),
        sql_optional_i64(sample.exchange_offset_ms),
        sql_quote(sample.ntp_sync_status.as_str())
    );
    connection.execute_batch(&sql)?;
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RawPayloadIndexRecord {
    pub run_id: String,
    pub source: String,
    pub endpoint_or_stream: String,
    pub condition_id: Option<String>,
    pub token_id: Option<String>,
    pub payload_hash: String,
    pub file_path: String,
}

pub fn record_raw_payload_index(
    connection: &SqliteConnection,
    record: &RawPayloadIndexRecord,
) -> Result<(), RepositoryError> {
    if !Path::new(&record.file_path).exists() {
        return Err(RepositoryError::ArtifactMissing(record.file_path.clone()));
    }

    let sql = format!(
        "INSERT INTO raw_payload_index \
         (run_id, source, endpoint_or_stream, condition_id, token_id, payload_hash, file_path) \
         VALUES ({}, {}, {}, {}, {}, {}, {});",
        sql_quote(&record.run_id),
        sql_quote(&record.source),
        sql_quote(&record.endpoint_or_stream),
        sql_optional_text(record.condition_id.as_deref()),
        sql_optional_text(record.token_id.as_deref()),
        sql_quote(&record.payload_hash),
        sql_quote(&record.file_path)
    );
    connection.execute_batch(&sql)?;
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MarketWindowRecord {
    pub run_id: String,
    pub window_key: String,
    pub condition_id: String,
    pub market_slug: String,
    pub up_token_id: Option<String>,
    pub down_token_id: Option<String>,
    pub end_time_ms: Option<i64>,
    pub time_remaining_s: Option<i64>,
    pub rules_hash: String,
    pub verdict: String,
    pub reject_reason: Option<String>,
    pub raw_payload_hash: String,
}

pub fn record_market_window(
    connection: &SqliteConnection,
    record: &MarketWindowRecord,
) -> Result<(), RepositoryError> {
    let sql = format!(
        "INSERT INTO market_windows \
         (run_id, window_key, condition_id, market_slug, up_token_id, down_token_id, \
         end_time_ms, time_remaining_s, rules_hash, verdict, reject_reason, raw_payload_hash) \
         VALUES ({}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {});",
        sql_quote(&record.run_id),
        sql_quote(&record.window_key),
        sql_quote(&record.condition_id),
        sql_quote(&record.market_slug),
        sql_optional_text(record.up_token_id.as_deref()),
        sql_optional_text(record.down_token_id.as_deref()),
        sql_optional_i64(record.end_time_ms),
        sql_optional_i64(record.time_remaining_s),
        sql_quote(&record.rules_hash),
        sql_quote(&record.verdict),
        sql_optional_text(record.reject_reason.as_deref()),
        sql_quote(&record.raw_payload_hash)
    );
    connection.execute_batch(&sql)?;
    Ok(())
}

#[derive(Clone, Debug)]
pub struct FeeSnapshotRecord {
    pub run_id: String,
    pub condition_id: String,
    pub window_key: String,
    pub fd_r: Option<String>,
    pub fd_e: Option<i64>,
    pub fd_to: Option<String>,
    pub tbf: i64,
    pub mbf: i64,
    pub fees_enabled: String,
    pub fees_enabled_source: String,
    pub fee_verdict: String,
    pub fee_rate_live: Option<String>,
    pub builder_fee_bps: i64,
    pub builder_code_enabled: bool,
    pub mos: Option<i64>,
    pub mts: Option<String>,
    pub source_payload_hash: String,
    pub observed_at: i64,
    pub doc_live_mismatch: bool,
    pub mismatch_detail: Option<String>,
}

pub fn record_fee_snapshot(
    connection: &SqliteConnection,
    record: &FeeSnapshotRecord,
) -> Result<(), RepositoryError> {
    let builder_enabled = if record.builder_code_enabled { 1 } else { 0 };
    let doc_mismatch = if record.doc_live_mismatch { 1 } else { 0 };
    let sql = format!(
        "INSERT INTO fee_snapshots \
         (run_id, condition_id, window_key, fd_r, fd_e, fd_to, tbf, mbf, \
         fees_enabled, fees_enabled_source, fee_verdict, fee_rate_live, \
         builder_fee_bps, builder_code_enabled, mos, mts, \
         source_payload_hash, observed_at, doc_live_mismatch, mismatch_detail) \
         VALUES ({}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {});",
        sql_quote(&record.run_id),
        sql_quote(&record.condition_id),
        sql_quote(&record.window_key),
        sql_optional_text(record.fd_r.as_deref()),
        sql_optional_i64(record.fd_e),
        sql_optional_text(record.fd_to.as_deref()),
        record.tbf,
        record.mbf,
        sql_quote(&record.fees_enabled),
        sql_quote(&record.fees_enabled_source),
        sql_quote(&record.fee_verdict),
        sql_optional_text(record.fee_rate_live.as_deref()),
        record.builder_fee_bps,
        builder_enabled,
        sql_optional_i64(record.mos),
        sql_optional_text(record.mts.as_deref()),
        sql_quote(&record.source_payload_hash),
        record.observed_at,
        doc_mismatch,
        sql_optional_text(record.mismatch_detail.as_deref())
    );
    connection.execute_batch(&sql)?;
    Ok(())
}

pub struct MarketWindowFeeUpdate<'a> {
    pub run_id: &'a str,
    pub window_key: &'a str,
    pub fee_rate_live: Option<&'a str>,
    pub mos: Option<i64>,
    pub mts: Option<&'a str>,
    pub up_token_id_clob: Option<&'a str>,
    pub down_token_id_clob: Option<&'a str>,
    pub fee_verdict: &'a str,
    pub doc_live_mismatch: bool,
}

pub fn update_market_window_fee_fields(
    connection: &SqliteConnection,
    update: &MarketWindowFeeUpdate<'_>,
) -> Result<(), RepositoryError> {
    let doc_mismatch_i = if update.doc_live_mismatch { 1 } else { 0 };
    let sql = format!(
        "UPDATE market_windows SET fee_rate_live = {}, mos = {}, mts = {}, \
         up_token_id_clob = {}, down_token_id_clob = {}, fee_verdict = {}, \
         doc_live_mismatch = {} WHERE run_id = {} AND window_key = {};",
        sql_optional_text(update.fee_rate_live),
        sql_optional_i64(update.mos),
        sql_optional_text(update.mts),
        sql_optional_text(update.up_token_id_clob),
        sql_optional_text(update.down_token_id_clob),
        sql_quote(update.fee_verdict),
        doc_mismatch_i,
        sql_quote(update.run_id),
        sql_quote(update.window_key),
    );
    connection.execute_batch(&sql)?;
    Ok(())
}

pub fn record_reference_snapshot(
    connection: &SqliteConnection,
    record: &ReferenceSnapshotRecord,
) -> Result<(), RepositoryError> {
    let sql = format!(
        "INSERT INTO reference_snapshots \
         (run_id, source, price_usd, timestamp_ms, snapshot_at_ms, age_ms, \
         status, staleness_reason, raw_payload_hash) \
         VALUES ({}, {}, {}, {}, {}, {}, {}, {}, {});",
        sql_quote(&record.run_id),
        sql_quote(&record.source),
        sql_quote(&record.price_usd),
        record.timestamp_ms,
        record.snapshot_at_ms,
        record.age_ms,
        sql_quote(&record.status),
        sql_optional_text(record.staleness_reason.as_deref()),
        sql_quote(&record.raw_payload_hash)
    );
    connection.execute_batch(&sql)?;
    Ok(())
}

pub fn fee_snapshot_exists_for_window(
    connection: &SqliteConnection,
    window_key: &str,
) -> Result<bool, RepositoryError> {
    let sql = format!(
        "SELECT COUNT(*) FROM fee_snapshots WHERE window_key = {};",
        sql_quote(window_key)
    );
    Ok(connection.query_single_i64(&sql)? > 0)
}

#[derive(Clone, Debug, PartialEq)]
pub struct BookSnapshotRecord {
    pub run_id: String,
    pub window_key: String,
    pub condition_id: String,
    pub token_id: String,
    pub side: String,
    pub best_bid: Option<f64>,
    pub best_ask: Option<f64>,
    pub bid_depth_1c: f64,
    pub ask_depth_1c: f64,
    pub best_ask_age_ms: Option<i64>,
    pub cancel_rate_1s: f64,
    pub replace_rate_1s: f64,
    pub spread_widening_bps_1s: f64,
    pub depth_delta_1s: f64,
    pub book_stability_score: f64,
    pub tick_size_stale: bool,
    pub raw_payload_hash: String,
}

pub fn record_book_snapshot(
    connection: &SqliteConnection,
    record: &BookSnapshotRecord,
) -> Result<(), RepositoryError> {
    let tick_size_stale = if record.tick_size_stale { 1 } else { 0 };
    let sql = format!(
        "INSERT INTO book_snapshots \
         (run_id, window_key, condition_id, token_id, side, best_bid, best_ask, \
         bid_depth_1c, ask_depth_1c, best_ask_age_ms, cancel_rate_1s, replace_rate_1s, \
         spread_widening_bps_1s, depth_delta_1s, book_stability_score, tick_size_stale, \
         raw_payload_hash) VALUES \
         ({}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {});",
        sql_quote(&record.run_id),
        sql_quote(&record.window_key),
        sql_quote(&record.condition_id),
        sql_quote(&record.token_id),
        sql_quote(&record.side),
        sql_optional_f64(record.best_bid),
        sql_optional_f64(record.best_ask),
        sql_f64(record.bid_depth_1c),
        sql_f64(record.ask_depth_1c),
        sql_optional_i64(record.best_ask_age_ms),
        sql_f64(record.cancel_rate_1s),
        sql_f64(record.replace_rate_1s),
        sql_f64(record.spread_widening_bps_1s),
        sql_f64(record.depth_delta_1s),
        sql_f64(record.book_stability_score),
        tick_size_stale,
        sql_quote(&record.raw_payload_hash)
    );
    connection.execute_batch(&sql)?;
    Ok(())
}

#[derive(Clone, Debug, PartialEq)]
pub struct DecisionRecord {
    pub run_id: String,
    pub window_key: String,
    pub condition_id: String,
    pub side: String,
    pub p_model: f64,
    pub p_ambiguous_50_50: f64,
    pub p_refund: f64,
    pub binary_mass: f64,
    pub expected_payout_side: f64,
    pub executable_vwap_price: f64,
    pub best_ask: f64,
    pub expected_fill_ratio: f64,
    pub fee_per_share: f64,
    pub slippage: f64,
    pub latency_buffer: f64,
    pub model_error_buffer: f64,
    pub settlement_ambiguity_buffer: f64,
    pub net_ev_side_per_share: f64,
    pub expected_order_ev: f64,
    pub conflict_spread: f64,
    pub conflict_verdict: String,
    pub reject_reason: Option<String>,
    pub first_failed_gate: Option<String>,
}

pub fn record_decision(
    connection: &SqliteConnection,
    record: &DecisionRecord,
) -> Result<i64, RepositoryError> {
    let reject_reason = record.reject_reason.as_deref().unwrap_or("NONE");
    let sql = format!(
        "INSERT INTO decisions \
         (run_id, window_key, condition_id, side, p_model, p_ambiguous_50_50, p_refund, \
         binary_mass, expected_payout_side, executable_vwap_price, best_ask, \
         expected_fill_ratio, fee_per_share, slippage, latency_buffer, model_error_buffer, \
         settlement_ambiguity_buffer, net_ev_side_per_share, expected_order_ev, \
         conflict_spread, conflict_verdict, reject_reason, first_failed_gate) VALUES \
         ({}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {});",
        sql_quote(&record.run_id),
        sql_quote(&record.window_key),
        sql_quote(&record.condition_id),
        sql_quote(&record.side),
        sql_f64(record.p_model),
        sql_f64(record.p_ambiguous_50_50),
        sql_f64(record.p_refund),
        sql_f64(record.binary_mass),
        sql_f64(record.expected_payout_side),
        sql_f64(record.executable_vwap_price),
        sql_f64(record.best_ask),
        sql_f64(record.expected_fill_ratio),
        sql_f64(record.fee_per_share),
        sql_f64(record.slippage),
        sql_f64(record.latency_buffer),
        sql_f64(record.model_error_buffer),
        sql_f64(record.settlement_ambiguity_buffer),
        sql_f64(record.net_ev_side_per_share),
        sql_f64(record.expected_order_ev),
        sql_f64(record.conflict_spread),
        sql_quote(&record.conflict_verdict),
        sql_quote(reject_reason),
        sql_optional_text(record.first_failed_gate.as_deref())
    );
    connection.execute_batch(&sql)?;
    Ok(connection.query_single_i64("SELECT last_insert_rowid();")?)
}

#[derive(Clone, Debug, PartialEq)]
pub struct RiskGateEvaluationRecord {
    pub run_id: String,
    pub decision_id: Option<i64>,
    pub window_key: String,
    pub gate_number: i64,
    pub gate_name: String,
    pub pass_fail: String,
    pub observed_value: String,
    pub threshold_value: String,
    pub reject_reason: Option<String>,
    pub first_failed_gate: Option<String>,
}

pub fn record_risk_gate_evaluation(
    connection: &SqliteConnection,
    record: &RiskGateEvaluationRecord,
) -> Result<(), RepositoryError> {
    let sql = format!(
        "INSERT INTO risk_gate_evaluations \
         (run_id, decision_id, window_key, gate_number, gate_name, pass_fail, observed_value, \
         threshold_value, reject_reason, first_failed_gate) VALUES \
         ({}, {}, {}, {}, {}, {}, {}, {}, {}, {});",
        sql_quote(&record.run_id),
        sql_optional_i64(record.decision_id),
        sql_quote(&record.window_key),
        record.gate_number,
        sql_quote(&record.gate_name),
        sql_quote(&record.pass_fail),
        sql_quote(&record.observed_value),
        sql_quote(&record.threshold_value),
        sql_optional_text(record.reject_reason.as_deref()),
        sql_optional_text(record.first_failed_gate.as_deref())
    );
    connection.execute_batch(&sql)?;
    Ok(())
}

fn ensure_secret_safe(field: &str, value: &str) -> Result<(), RepositoryError> {
    if contains_private_key_pattern(value) {
        Err(RepositoryError::UnsafeReportValue(format!(
            "{field} contains private key-shaped material"
        )))
    } else {
        Ok(())
    }
}

fn contains_private_key_pattern(value: &str) -> bool {
    let chars = value.chars().collect::<Vec<char>>();
    if chars.len() < 66 {
        return false;
    }

    chars.windows(66).any(|window| {
        window[0] == '0'
            && window[1] == 'x'
            && window[2..]
                .iter()
                .all(|character| character.is_ascii_hexdigit())
    })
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

fn sql_optional_i64(value: Option<i64>) -> String {
    match value {
        Some(value) => value.to_string(),
        None => "NULL".to_string(),
    }
}

fn sql_f64(value: f64) -> String {
    format!("{value:.12}")
}

fn sql_optional_f64(value: Option<f64>) -> String {
    match value {
        Some(value) => sql_f64(value),
        None => "NULL".to_string(),
    }
}

fn sql_optional_text(value: Option<&str>) -> String {
    match value {
        Some(value) => sql_quote(value),
        None => "NULL".to_string(),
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
