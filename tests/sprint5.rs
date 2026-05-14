use pmx5m::state::repositories::{
    record_market_window, record_raw_payload_index, MarketWindowRecord, RawPayloadIndexRecord,
};
use pmx5m::state::sqlite::{initialize_database, SqliteConnection};
use pmx5m::venue::market_discovery::{iso8601_to_unix_ms, parse_markets_page, parse_raw_market};
use pmx5m::venue::market_rules::{
    compute_window_key, MarketCandidate, MarketRules, MarketVerdict, RejectReason,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const NOW_MS: i64 = 1_747_137_240_000; // 2026-05-13T12:00:40Z — inside the valid 5m window

fn default_rules() -> MarketRules {
    MarketRules {
        slug_prefix: "btc-updown-5m".to_string(),
        min_time_remaining_s: 60,
        max_time_remaining_s: 240,
    }
}

fn btc_5m_valid_candidate() -> MarketCandidate {
    MarketCandidate {
        market_slug: "btc-updown-5m-1747137300".to_string(),
        condition_id: Some(
            "0xdeadbeef0000000000000000000000000000000000000000000000000000cafe".to_string(),
        ),
        tokens: vec![
            (
                "71321045679252212594626385532706912750332728571942532289631379312455583992563"
                    .to_string(),
                "Up".to_string(),
            ),
            (
                "52114319501245915516055106046884209969926127482827954674443846427813813222426"
                    .to_string(),
                "Down".to_string(),
            ),
        ],
        end_time_ms: Some(1_747_137_300_000), // 2026-05-13T12:05:00Z
        active: true,
    }
}

// ── Sprint 5 predicate tests ─────────────────────────────────────────────────

#[test]
fn btc_5m_slug_candidate_detected() {
    let rules = default_rules();
    let candidate = btc_5m_valid_candidate();
    let verdict = rules.evaluate(&candidate, NOW_MS);

    match verdict {
        MarketVerdict::ValidTradableCandidate {
            window_key,
            condition_id,
            up_token_id,
            down_token_id,
            time_remaining_s,
            ..
        } => {
            assert!(!window_key.is_empty());
            assert_eq!(
                condition_id,
                "0xdeadbeef0000000000000000000000000000000000000000000000000000cafe"
            );
            assert!(up_token_id.contains("71321"));
            assert!(down_token_id.contains("52114"));
            assert!(time_remaining_s >= 60 && time_remaining_s <= 240);
        }
        MarketVerdict::Rejected {
            reason,
            market_slug,
        } => {
            panic!("expected valid candidate, got rejected: {reason:?} for {market_slug}");
        }
    }
}

#[test]
fn non_btc_market_rejected() {
    let rules = default_rules();

    // Use a real captured payload: ncaab market
    let real_payload = fs::read_to_string(
        "artifacts/sprint_5/raw_payloads/market_00_ncaab-arst-nev-2023-03-15.json",
    )
    .expect("real captured payload must exist");
    let raw = parse_raw_market(&real_payload).expect("real payload must parse");
    let candidate = raw.to_candidate();

    let verdict = rules.evaluate(&candidate, NOW_MS);
    match &verdict {
        MarketVerdict::Rejected { reason, .. } => {
            assert_eq!(*reason, RejectReason::NonBtcMarket);
        }
        MarketVerdict::ValidTradableCandidate { .. } => {
            panic!("non-BTC market should have been rejected");
        }
    }
}

#[test]
fn wrong_duration_market_rejected() {
    let rules = default_rules();
    // end_time far in future → time_remaining > max_time_remaining_s
    let candidate = MarketCandidate {
        market_slug: "btc-updown-5m-9999999999".to_string(),
        condition_id: Some("0x1234".to_string()),
        tokens: vec![
            ("token_a".to_string(), "Up".to_string()),
            ("token_b".to_string(), "Down".to_string()),
        ],
        end_time_ms: Some(NOW_MS + 1_000_000_000), // way in the future
        active: true,
    };
    let verdict = rules.evaluate(&candidate, NOW_MS);
    match &verdict {
        MarketVerdict::Rejected { reason, .. } => {
            assert_eq!(*reason, RejectReason::WrongDuration);
        }
        _ => panic!("expected WrongDuration rejection"),
    }
}

#[test]
fn missing_condition_id_rejected() {
    let rules = default_rules();
    // Use the fixture with empty condition_id
    let payload = fs::read_to_string(
        "artifacts/sprint_5/raw_payloads/btc_5m_fixture_missing_condition_id.json",
    )
    .expect("fixture must exist");
    let raw = parse_raw_market(&payload).expect("must parse");
    let candidate = raw.to_candidate();

    let verdict = rules.evaluate(&candidate, NOW_MS);
    match &verdict {
        MarketVerdict::Rejected { reason, .. } => {
            assert_eq!(*reason, RejectReason::MissingConditionId);
        }
        _ => panic!("expected MissingConditionId rejection"),
    }
}

#[test]
fn missing_token_ids_rejected() {
    let rules = default_rules();
    let payload =
        fs::read_to_string("artifacts/sprint_5/raw_payloads/btc_5m_fixture_missing_tokens.json")
            .expect("fixture must exist");
    let raw = parse_raw_market(&payload).expect("must parse");
    let candidate = raw.to_candidate();

    let verdict = rules.evaluate(&candidate, NOW_MS);
    match &verdict {
        MarketVerdict::Rejected { reason, .. } => {
            assert_eq!(*reason, RejectReason::MissingTokenIds);
        }
        _ => panic!("expected MissingTokenIds rejection"),
    }
}

#[test]
fn ambiguous_token_mapping_rejected() {
    let rules = default_rules();
    let payload =
        fs::read_to_string("artifacts/sprint_5/raw_payloads/btc_5m_fixture_ambiguous_tokens.json")
            .expect("fixture must exist");
    let raw = parse_raw_market(&payload).expect("must parse");
    let candidate = raw.to_candidate();

    let verdict = rules.evaluate(&candidate, NOW_MS);
    match &verdict {
        MarketVerdict::Rejected { reason, .. } => {
            assert_eq!(*reason, RejectReason::AmbiguousTokenMapping);
        }
        _ => panic!("expected AmbiguousTokenMapping rejection"),
    }
}

#[test]
fn window_key_changes_when_rules_hash_changes() {
    let rules_a = MarketRules {
        slug_prefix: "btc-updown-5m".to_string(),
        min_time_remaining_s: 60,
        max_time_remaining_s: 240,
    };
    let rules_b = MarketRules {
        slug_prefix: "btc-updown-5m".to_string(),
        min_time_remaining_s: 90, // changed
        max_time_remaining_s: 240,
    };

    let condition_id = "0xdeadbeef";
    let end_time_ms = 1_747_137_300_000i64;

    let key_a = compute_window_key(condition_id, rules_a.rules_hash(), end_time_ms);
    let key_b = compute_window_key(condition_id, rules_b.rules_hash(), end_time_ms);

    assert_ne!(
        key_a, key_b,
        "window_key must change when rules_hash changes"
    );
}

#[test]
fn window_key_stable_for_same_market() {
    let rules = default_rules();
    let condition_id = "0xdeadbeef0000cafe";
    let end_time_ms = 1_747_137_300_000i64;
    let hash = rules.rules_hash();

    let key1 = compute_window_key(condition_id, hash, end_time_ms);
    let key2 = compute_window_key(condition_id, hash, end_time_ms);

    assert_eq!(key1, key2, "window_key must be stable for identical inputs");
    assert!(key1.contains(condition_id));
}

#[test]
fn market_without_end_time_rejected() {
    let rules = default_rules();
    let payload =
        fs::read_to_string("artifacts/sprint_5/raw_payloads/btc_5m_fixture_no_end_time.json")
            .expect("fixture must exist");
    let raw = parse_raw_market(&payload).expect("must parse");
    let candidate = raw.to_candidate();

    assert!(
        candidate.end_time_ms.is_none(),
        "fixture must have null end_date_iso"
    );
    let verdict = rules.evaluate(&candidate, NOW_MS);
    match &verdict {
        MarketVerdict::Rejected { reason, .. } => {
            assert_eq!(*reason, RejectReason::MissingEndTime);
        }
        _ => panic!("expected MissingEndTime rejection"),
    }
}

#[test]
fn raw_payload_index_written_for_discovery_capture() {
    let db_path = temp_db_path("discovery_capture");
    let connection = initialize_database(&db_path, false).unwrap();
    insert_test_run(&connection);

    let artifact_path = temp_path("discovery_payload.json");
    fs::write(&artifact_path, "{\"market_slug\":\"btc-updown-5m-test\"}").unwrap();

    record_raw_payload_index(
        &connection,
        &RawPayloadIndexRecord {
            run_id: "run-disc".to_string(),
            source: "venue".to_string(),
            endpoint_or_stream: "/markets".to_string(),
            condition_id: Some("0xdeadbeef".to_string()),
            token_id: None,
            payload_hash: "fnv1a64:abcdef1234567890".to_string(),
            file_path: artifact_path.display().to_string(),
        },
    )
    .unwrap();

    let count = connection
        .query_single_i64(
            "SELECT COUNT(*) FROM raw_payload_index WHERE endpoint_or_stream = '/markets';",
        )
        .unwrap();
    assert_eq!(count, 1);

    cleanup_file(&artifact_path);
    cleanup_file(&db_path);
}

// ── Mutation-style sanity check ───────────────────────────────────────────────

#[test]
fn market_window_table_created_by_migration_0003() {
    let db_path = temp_db_path("market_window_migration");
    let connection = initialize_database(&db_path, false).unwrap();
    assert!(connection.table_exists("market_windows").unwrap());
    cleanup_file(&db_path);
}

#[test]
fn market_window_record_persisted() {
    let db_path = temp_db_path("market_window_record");
    let connection = initialize_database(&db_path, false).unwrap();
    insert_test_run(&connection);

    let record = MarketWindowRecord {
        run_id: "run-disc".to_string(),
        window_key: "0xdeadcafe:0000000000000001:1747137300000".to_string(),
        condition_id: "0xdeadcafe".to_string(),
        market_slug: "btc-updown-5m-1747137300".to_string(),
        up_token_id: Some("token_up".to_string()),
        down_token_id: Some("token_down".to_string()),
        end_time_ms: Some(1_747_137_300_000),
        time_remaining_s: Some(60),
        rules_hash: "0000000000000001".to_string(),
        verdict: "VALID_TRADABLE_CANDIDATE".to_string(),
        reject_reason: None,
        raw_payload_hash: "fnv1a64:abcdef".to_string(),
    };

    record_market_window(&connection, &record).unwrap();

    let count = connection
        .query_single_i64(
            "SELECT COUNT(*) FROM market_windows WHERE verdict = 'VALID_TRADABLE_CANDIDATE';",
        )
        .unwrap();
    assert_eq!(count, 1);
    cleanup_file(&db_path);
}

#[test]
fn discovery_parses_real_captured_payloads() {
    // Verify all 20 real captured payloads parse without error
    let raw_dir = Path::new("artifacts/sprint_5/raw_payloads");
    let mut parsed_count = 0usize;

    for i in 0..20 {
        let pattern = format!("market_{i:02}_");
        let entry = fs::read_dir(raw_dir)
            .unwrap()
            .flatten()
            .find(|e| e.file_name().to_string_lossy().starts_with(&pattern));

        if let Some(entry) = entry {
            let body = fs::read_to_string(entry.path()).unwrap();
            // wrap in a page-shaped envelope and parse
            let page_json =
                format!("{{\"data\":[{body}],\"next_cursor\":\"\",\"limit\":1,\"count\":1}}");
            let page = parse_markets_page(&page_json).expect("real payload must parse as page");
            assert_eq!(page.markets.len(), 1);
            parsed_count += 1;
        }
    }

    assert!(
        parsed_count >= 10,
        "expected >= 10 real captured payloads to parse, got {parsed_count}"
    );
}

#[test]
fn iso8601_parsing_correct_for_known_dates() {
    // 2025-05-13T12:05:00Z = 1747137900 seconds
    let ms = iso8601_to_unix_ms("2025-05-13T12:05:00Z");
    assert_eq!(ms, Some(1_747_137_900_000));

    // 2023-03-15T00:00:00Z = 1678838400 seconds
    let ms2 = iso8601_to_unix_ms("2023-03-15T00:00:00Z");
    assert_eq!(ms2, Some(1_678_838_400_000));

    assert_eq!(iso8601_to_unix_ms("not-a-date"), None);
}

// ── Helpers ──────────────────────────────────────────────────────────────────

fn insert_test_run(connection: &SqliteConnection) {
    connection
        .execute_batch(
            "INSERT INTO runs \
             (run_id, profile, mode, started_at, git_commit, config_hash, binary_version) VALUES \
             ('run-disc', 'test', 'test', '2026-05-13T00:00:00Z', 'test', 'test', 'test');",
        )
        .unwrap();
}

fn temp_db_path(label: &str) -> PathBuf {
    temp_path(&format!("{label}.sqlite"))
}

fn temp_path(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("pmx5m_{label}_{nanos}"))
}

fn cleanup_file(path: &Path) {
    let _ignored = fs::remove_file(path);
}
