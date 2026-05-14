use pmx5m::state::repositories::{
    fee_snapshot_exists_for_window, record_fee_snapshot, FeeSnapshotRecord,
};
use pmx5m::state::sqlite::initialize_database;
use pmx5m::strategy::fee_model::{validate_order_size, validate_tick_size, FeeModelInput};
use pmx5m::venue::clob_market_info::{parse_clob_market_info_body, ClobMarketInfo};
use pmx5m::venue::fee_schema::{
    FeeAuthority, FeeSchema, FeeVerdict, FeesEnabled, FeesEnabledSource,
};
use pmx5m::venue::market_discovery::parse_raw_market;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_db_path() -> PathBuf {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    PathBuf::from(format!("/tmp/pmx5m_sprint6_test_{ts}.db"))
}

fn temp_db() -> pmx5m::state::sqlite::SqliteConnection {
    let path = temp_db_path();
    initialize_database(&path, false).expect("temp db must initialize")
}

fn minimal_fee_snapshot(run_id: &str, condition_id: &str, window_key: &str) -> FeeSnapshotRecord {
    FeeSnapshotRecord {
        run_id: run_id.to_string(),
        condition_id: condition_id.to_string(),
        window_key: window_key.to_string(),
        fd_r: None,
        fd_e: None,
        fd_to: None,
        tbf: 0,
        mbf: 0,
        fees_enabled: "UNKNOWN".to_string(),
        fees_enabled_source: "UNKNOWN".to_string(),
        fee_verdict: "NO_TRADE_FEE_DETAILS_MISSING".to_string(),
        fee_rate_live: None,
        builder_fee_bps: 0,
        builder_code_enabled: false,
        mos: Some(5),
        mts: Some("0.01".to_string()),
        source_payload_hash: "fnv1a64:0000000000000001".to_string(),
        observed_at: 1_747_137_240_000,
        doc_live_mismatch: true,
        mismatch_detail: Some("PDR §7.4 fields absent: fd, tbf, mbf, fees_enabled".to_string()),
    }
}

// ── 1. clob_market_info_required_before_trade ────────────────────────────────

#[test]
fn clob_market_info_required_before_trade() {
    let db = temp_db();
    let window_key = "0xdeadbeef:0000000000000001:1747137300000";
    let exists = fee_snapshot_exists_for_window(&db, window_key)
        .expect("fee_snapshot_exists query must succeed");
    assert!(
        !exists,
        "no fee snapshot recorded yet — trade must be blocked until clob_market_info is fetched"
    );
}

// ── 2. fee_rate_missing_rejects_trade ────────────────────────────────────────

#[test]
fn fee_rate_missing_rejects_trade() {
    let schema = FeeSchema {
        fd_present: true,
        fd_r: None,
        fd_e: None,
        fd_to: None,
        tbf: 0,
        mbf: 0,
        fees_enabled: FeesEnabled::True,
        fees_enabled_source: FeesEnabledSource::MarketObject,
        builder_fee_bps: 0,
        builder_code_enabled: false,
        schema_conflict: false,
    };
    assert_eq!(schema.evaluate(), FeeVerdict::NoTradeFeeRateMissing);
}

// ── 3. fee_details_missing_rejects_trade ─────────────────────────────────────

#[test]
fn fee_details_missing_rejects_trade() {
    let schema = FeeSchema {
        fd_present: false,
        fd_r: None,
        fd_e: None,
        fd_to: None,
        tbf: 0,
        mbf: 0,
        fees_enabled: FeesEnabled::True,
        fees_enabled_source: FeesEnabledSource::MarketObject,
        builder_fee_bps: 0,
        builder_code_enabled: false,
        schema_conflict: false,
    };
    assert_eq!(schema.evaluate(), FeeVerdict::NoTradeFeeDetailsMissing);
}

// ── 4. fee_schema_conflict_rejects_trade ─────────────────────────────────────

#[test]
fn fee_schema_conflict_rejects_trade() {
    let schema = FeeSchema {
        fd_present: true,
        fd_r: Some("0.02".to_string()),
        fd_e: None,
        fd_to: None,
        tbf: 0,
        mbf: 0,
        fees_enabled: FeesEnabled::True,
        fees_enabled_source: FeesEnabledSource::ClobInfo,
        builder_fee_bps: 0,
        builder_code_enabled: false,
        schema_conflict: true,
    };
    assert_eq!(schema.evaluate(), FeeVerdict::NoTradeFeeSchemaConflict);
}

// ── 5. fee_authority_prefers_fd_when_present ─────────────────────────────────

#[test]
fn fee_authority_prefers_fd_when_present() {
    let schema = FeeSchema {
        fd_present: true,
        fd_r: Some("0.02".to_string()),
        fd_e: Some(4),
        fd_to: Some("TAKER".to_string()),
        tbf: 500,
        mbf: 200,
        fees_enabled: FeesEnabled::True,
        fees_enabled_source: FeesEnabledSource::ClobInfo,
        builder_fee_bps: 0,
        builder_code_enabled: false,
        schema_conflict: false,
    };
    assert_eq!(schema.authority(), FeeAuthority::FdAuthoritative);
    match schema.evaluate() {
        FeeVerdict::Ok { fee_rate_live } => {
            assert_eq!(fee_rate_live, "0.02", "fd.r must be used, not tbf");
        }
        other => panic!("expected Ok, got {:?}", other),
    }
}

// ── 6. fee_authority_blocks_tbf_only_without_proven_conversion ───────────────

#[test]
fn fee_authority_blocks_tbf_only_without_proven_conversion() {
    let schema = FeeSchema {
        fd_present: false,
        fd_r: None,
        fd_e: None,
        fd_to: None,
        tbf: 200,
        mbf: 100,
        fees_enabled: FeesEnabled::True,
        fees_enabled_source: FeesEnabledSource::MarketObject,
        builder_fee_bps: 0,
        builder_code_enabled: false,
        schema_conflict: false,
    };
    assert_eq!(schema.authority(), FeeAuthority::NoFeeData);
    assert_eq!(
        schema.evaluate(),
        FeeVerdict::NoTradeFeeDetailsMissing,
        "tbf present without fd must block trading (no documented conversion)"
    );
}

// ── 7. fee_schema_conflict_uses_documented_equivalence_only ──────────────────

#[test]
fn fee_schema_conflict_uses_documented_equivalence_only() {
    // fd.r = "0.02" and tbf = 200 do NOT constitute a conflict because there
    // is no documented conversion from fd.r to tbf in the PDR.
    let schema = FeeSchema {
        fd_present: true,
        fd_r: Some("0.02".to_string()),
        fd_e: None,
        fd_to: None,
        tbf: 200,
        mbf: 100,
        fees_enabled: FeesEnabled::True,
        fees_enabled_source: FeesEnabledSource::ClobInfo,
        builder_fee_bps: 0,
        builder_code_enabled: false,
        schema_conflict: false,
    };
    assert_ne!(
        schema.evaluate(),
        FeeVerdict::NoTradeFeeSchemaConflict,
        "fd.r vs tbf mismatch alone must not trigger conflict without documented equivalence"
    );
}

// ── 8. fees_enabled_unknown_with_fd_warns_not_blocks ─────────────────────────

#[test]
fn fees_enabled_unknown_with_fd_warns_not_blocks() {
    let schema = FeeSchema {
        fd_present: true,
        fd_r: Some("0.015".to_string()),
        fd_e: None,
        fd_to: None,
        tbf: 0,
        mbf: 0,
        fees_enabled: FeesEnabled::Unknown,
        fees_enabled_source: FeesEnabledSource::Unknown,
        builder_fee_bps: 0,
        builder_code_enabled: false,
        schema_conflict: false,
    };
    match schema.evaluate() {
        FeeVerdict::FeesEnabledUnknownWarn { fee_rate_live } => {
            assert_eq!(fee_rate_live, "0.015");
            assert!(
                schema.evaluate().allows_trading(),
                "FEES_ENABLED_UNKNOWN_WARN must allow trading when fd.r present"
            );
        }
        other => panic!("expected FeesEnabledUnknownWarn, got {:?}", other),
    }
}

// ── 9. fees_enabled_unknown_without_fd_blocks ────────────────────────────────

#[test]
fn fees_enabled_unknown_without_fd_blocks() {
    let schema = FeeSchema {
        fd_present: false,
        fd_r: None,
        fd_e: None,
        fd_to: None,
        tbf: 0,
        mbf: 0,
        fees_enabled: FeesEnabled::Unknown,
        fees_enabled_source: FeesEnabledSource::Unknown,
        builder_fee_bps: 0,
        builder_code_enabled: false,
        schema_conflict: false,
    };
    assert_eq!(
        schema.evaluate(),
        FeeVerdict::NoTradeFeeSchemaUnknown,
        "fees_enabled UNKNOWN + no fd must block trading"
    );
    assert!(!schema.evaluate().allows_trading());
}

// ── 10. fee_model_uses_live_market_fee_data ───────────────────────────────────

#[test]
fn fee_model_uses_live_market_fee_data() {
    let schema = FeeSchema {
        fd_present: true,
        fd_r: Some("0.015".to_string()),
        fd_e: None,
        fd_to: None,
        tbf: 0,
        mbf: 0,
        fees_enabled: FeesEnabled::True,
        fees_enabled_source: FeesEnabledSource::ClobInfo,
        builder_fee_bps: 0,
        builder_code_enabled: false,
        schema_conflict: false,
    };
    let input = FeeModelInput::from_live_schema(
        "0xcafe".to_string(),
        &schema,
        1_747_137_240_000,
        "fnv1a64:abc".to_string(),
    );
    assert!(input.validate().is_ok(), "live schema must pass validation");
    match input.evaluate() {
        FeeVerdict::Ok { fee_rate_live } => {
            assert_eq!(fee_rate_live, "0.015");
        }
        other => panic!("expected Ok, got {:?}", other),
    }
}

// ── 11. hardcoded_fee_rate_mutation_fails ────────────────────────────────────

#[test]
fn hardcoded_fee_rate_mutation_fails() {
    let input = FeeModelInput::from_hardcoded_rate(
        "0.02".to_string(),
        "0xcafe".to_string(),
        1_747_137_240_000,
        "fnv1a64:abc".to_string(),
    );
    assert!(
        input.validate().is_err(),
        "hardcoded fee rate must fail validate() — NO_HARDCODED_PRODUCTION_FEE_RATE"
    );
    let err = input.validate().unwrap_err();
    assert_eq!(err, "NO_HARDCODED_PRODUCTION_FEE_RATE");
}

// ── 12. builder_fee_enabled_requires_explicit_fee ────────────────────────────

#[test]
fn builder_fee_enabled_requires_explicit_fee() {
    let schema = FeeSchema {
        fd_present: true,
        fd_r: Some("0.02".to_string()),
        fd_e: None,
        fd_to: None,
        tbf: 0,
        mbf: 0,
        fees_enabled: FeesEnabled::True,
        fees_enabled_source: FeesEnabledSource::ClobInfo,
        builder_fee_bps: -1,
        builder_code_enabled: true,
        schema_conflict: false,
    };
    assert_eq!(
        schema.evaluate(),
        FeeVerdict::NoTradeBuilderFeeUnknown,
        "builder_code_enabled=true with negative builder_fee_bps must block"
    );
}

// ── 13. minimum_order_size_enforced ──────────────────────────────────────────

#[test]
fn minimum_order_size_enforced() {
    let mos = 15i64;
    assert!(
        validate_order_size(10, mos).is_err(),
        "order size 10 < mos 15 must be rejected"
    );
    assert!(
        validate_order_size(15, mos).is_ok(),
        "order size 15 == mos 15 must be accepted"
    );
    assert!(
        validate_order_size(20, mos).is_ok(),
        "order size 20 > mos 15 must be accepted"
    );
    let info = parse_clob_market_info_body(
        include_str!("../artifacts/sprint_6/raw_payloads/clob_info_fixture_btc5m.json"),
        "0xdeadbeef0000000000000000000000000000000000000000000000000000cafe",
    )
    .expect("fixture must parse");
    assert_eq!(info.mos, 5, "btc5m fixture mos must be 5");
    assert!(
        validate_order_size(3, info.mos).is_err(),
        "order size 3 < fixture mos 5 must be rejected"
    );
}

// ── 14. tick_size_enforced ────────────────────────────────────────────────────

#[test]
fn tick_size_enforced() {
    assert!(
        validate_tick_size("0.50", "0.01").is_ok(),
        "0.50 is a multiple of 0.01"
    );
    assert!(
        validate_tick_size("0.505", "0.01").is_err(),
        "0.505 is NOT a multiple of 0.01"
    );
    assert!(
        validate_tick_size("0.001", "0.001").is_ok(),
        "0.001 is a multiple of 0.001"
    );
    assert!(
        validate_tick_size("0.0015", "0.001").is_err(),
        "0.0015 is NOT a multiple of 0.001"
    );
    let info = parse_clob_market_info_body(
        include_str!("../artifacts/sprint_6/raw_payloads/clob_info_fixture_btc5m.json"),
        "0xdeadbeef0000000000000000000000000000000000000000000000000000cafe",
    )
    .expect("fixture must parse");
    assert_eq!(info.mts, "0.01", "btc5m fixture mts must be 0.01");
    assert!(
        validate_tick_size("0.505", &info.mts).is_err(),
        "0.505 not aligned to fixture mts 0.01"
    );
}

// ── 15. fee_details_persisted ─────────────────────────────────────────────────

#[test]
fn fee_details_persisted() {
    let db = temp_db();
    let run_id = "shadow-market-info-test-15";
    db.execute_batch(&format!(
        "INSERT INTO runs (run_id, profile, mode, started_at, git_commit, config_hash, binary_version) \
         VALUES ('{run_id}', 'test', 'test', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), 'test', 'test', 'test');"
    ))
    .expect("run insert must succeed");

    let record = minimal_fee_snapshot(
        run_id,
        "0xdeadbeef0000000000000000000000000000000000000000000000000000cafe",
        "0xdeadbeef0000000000000000000000000000000000000000000000000000cafe:0000000000000001:1747137300000",
    );
    record_fee_snapshot(&db, &record).expect("record_fee_snapshot must succeed");

    let count = db
        .query_single_i64("SELECT COUNT(*) FROM fee_snapshots;")
        .expect("count query must succeed");
    assert_eq!(count, 1, "one fee_snapshot row must be persisted");

    let tbf = db
        .query_single_i64("SELECT tbf FROM fee_snapshots LIMIT 1;")
        .expect("tbf query must succeed");
    assert_eq!(tbf, 0, "tbf must be persisted as 0");
}

// ── 16. fee_snapshot_required_before_decision_trade ──────────────────────────

#[test]
fn fee_snapshot_required_before_decision_trade() {
    let db = temp_db();
    let run_id = "shadow-market-info-test-16";
    db.execute_batch(&format!(
        "INSERT INTO runs (run_id, profile, mode, started_at, git_commit, config_hash, binary_version) \
         VALUES ('{run_id}', 'test', 'test', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), 'test', 'test', 'test');"
    ))
    .expect("run insert must succeed");

    let window_key = "0xcafe:0000000000000001:1747137300000";
    let before =
        fee_snapshot_exists_for_window(&db, window_key).expect("exists query must succeed");
    assert!(
        !before,
        "no fee_snapshot before market-info fetch must block any trade decision"
    );

    let record = minimal_fee_snapshot(run_id, "0xcafe", window_key);
    record_fee_snapshot(&db, &record).expect("record must succeed");

    let after = fee_snapshot_exists_for_window(&db, window_key).expect("exists query must succeed");
    assert!(after, "fee_snapshot must exist after recording");
}

// ── 17. token_ids_match_discovery_payload ────────────────────────────────────

#[test]
fn token_ids_match_discovery_payload() {
    let discovery_payload =
        include_str!("../artifacts/sprint_5/raw_payloads/btc_5m_fixture_valid.json");
    let raw = parse_raw_market(discovery_payload).expect("fixture must parse");

    let clob_body = include_str!("../artifacts/sprint_6/raw_payloads/clob_info_fixture_btc5m.json");
    let clob_info =
        parse_clob_market_info_body(clob_body, &raw.condition_id).expect("clob fixture must parse");

    let raw_up_id = raw
        .tokens
        .iter()
        .find(|(_, o)| o.eq_ignore_ascii_case("up"))
        .map(|(t, _)| t.as_str());
    let raw_down_id = raw
        .tokens
        .iter()
        .find(|(_, o)| o.eq_ignore_ascii_case("down"))
        .map(|(t, _)| t.as_str());

    assert_eq!(
        raw_up_id,
        clob_info.up_token_id.as_deref(),
        "up token id from clob-markets must match discovery payload"
    );
    assert_eq!(
        raw_down_id,
        clob_info.down_token_id.as_deref(),
        "down token id from clob-markets must match discovery payload"
    );
}

// ── 18. doc_live_mismatch_logged_when_fields_conflict ────────────────────────

#[test]
fn doc_live_mismatch_logged_when_fields_conflict() {
    let clob_body = include_str!("../artifacts/sprint_6/raw_payloads/clob_info_fixture_btc5m.json");
    let info = parse_clob_market_info_body(clob_body, "0xdeadbeef").expect("fixture must parse");

    assert!(
        info.doc_live_mismatch,
        "live /clob-markets response without fd/tbf/mbf/fees_enabled must set doc_live_mismatch"
    );
    let detail = info.mismatch_detail.as_deref().unwrap_or("");
    assert!(
        detail.contains("fd") || detail.contains("tbf") || detail.contains("fees_enabled"),
        "mismatch_detail must name the absent PDR fee fields; got: {detail}"
    );
    assert!(
        ClobMarketInfo::fnv1a_hash(clob_body).starts_with("fnv1a64:"),
        "payload_hash must use FNV-1a 64-bit format"
    );
}
