use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarketRules {
    pub slug_prefix: String,
    pub min_time_remaining_s: u64,
    pub max_time_remaining_s: u64,
}

impl MarketRules {
    pub fn rules_hash(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.slug_prefix.hash(&mut hasher);
        self.min_time_remaining_s.hash(&mut hasher);
        self.max_time_remaining_s.hash(&mut hasher);
        hasher.finish()
    }

    pub fn evaluate(&self, candidate: &MarketCandidate, now_ms: i64) -> MarketVerdict {
        if !candidate.market_slug.starts_with(&self.slug_prefix) {
            return MarketVerdict::Rejected {
                reason: if candidate.market_slug.contains("btc") {
                    RejectReason::WrongDuration
                } else {
                    RejectReason::NonBtcMarket
                },
                market_slug: candidate.market_slug.clone(),
            };
        }

        let condition_id = match candidate.condition_id.as_deref() {
            Some(id) if !id.is_empty() => id.to_string(),
            _ => {
                return MarketVerdict::Rejected {
                    reason: RejectReason::MissingConditionId,
                    market_slug: candidate.market_slug.clone(),
                };
            }
        };

        let end_time_ms = match candidate.end_time_ms {
            Some(t) => t,
            None => {
                return MarketVerdict::Rejected {
                    reason: RejectReason::MissingEndTime,
                    market_slug: candidate.market_slug.clone(),
                };
            }
        };

        let time_remaining_ms = end_time_ms - now_ms;
        let time_remaining_s = time_remaining_ms / 1000;

        if time_remaining_s < 0 || (time_remaining_s as u64) < self.min_time_remaining_s {
            return MarketVerdict::Rejected {
                reason: RejectReason::WrongDuration,
                market_slug: candidate.market_slug.clone(),
            };
        }

        if (time_remaining_s as u64) > self.max_time_remaining_s {
            return MarketVerdict::Rejected {
                reason: RejectReason::WrongDuration,
                market_slug: candidate.market_slug.clone(),
            };
        }

        if candidate.tokens.len() != 2 {
            if candidate.tokens.is_empty() {
                return MarketVerdict::Rejected {
                    reason: RejectReason::MissingTokenIds,
                    market_slug: candidate.market_slug.clone(),
                };
            }
            return MarketVerdict::Rejected {
                reason: RejectReason::AmbiguousTokenMapping,
                market_slug: candidate.market_slug.clone(),
            };
        }

        let up_entry = candidate
            .tokens
            .iter()
            .find(|(_, outcome)| outcome.eq_ignore_ascii_case("up"));
        let down_entry = candidate
            .tokens
            .iter()
            .find(|(_, outcome)| outcome.eq_ignore_ascii_case("down"));

        let (up_token_id, down_token_id) = match (up_entry, down_entry) {
            (Some((up, _)), Some((down, _))) => (up.clone(), down.clone()),
            _ => {
                return MarketVerdict::Rejected {
                    reason: RejectReason::AmbiguousTokenMapping,
                    market_slug: candidate.market_slug.clone(),
                };
            }
        };

        let rules_hash = self.rules_hash();
        let wk = compute_window_key(&condition_id, rules_hash, end_time_ms);

        MarketVerdict::ValidTradableCandidate {
            window_key: wk,
            condition_id,
            up_token_id,
            down_token_id,
            end_time_ms,
            time_remaining_s,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarketCandidate {
    pub market_slug: String,
    pub condition_id: Option<String>,
    pub tokens: Vec<(String, String)>,
    pub end_time_ms: Option<i64>,
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RejectReason {
    NonBtcMarket,
    WrongDuration,
    MissingConditionId,
    MissingTokenIds,
    AmbiguousTokenMapping,
    MissingEndTime,
}

impl RejectReason {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::NonBtcMarket => "NON_BTC_MARKET",
            Self::WrongDuration => "WRONG_DURATION",
            Self::MissingConditionId => "MISSING_CONDITION_ID",
            Self::MissingTokenIds => "MISSING_TOKEN_IDS",
            Self::AmbiguousTokenMapping => "AMBIGUOUS_TOKEN_MAPPING",
            Self::MissingEndTime => "MISSING_END_TIME",
        }
    }
}

#[derive(Clone, Debug)]
pub enum MarketVerdict {
    ValidTradableCandidate {
        window_key: String,
        condition_id: String,
        up_token_id: String,
        down_token_id: String,
        end_time_ms: i64,
        time_remaining_s: i64,
    },
    Rejected {
        reason: RejectReason,
        market_slug: String,
    },
}

impl MarketVerdict {
    pub fn verdict_str(&self) -> &'static str {
        match self {
            Self::ValidTradableCandidate { .. } => "VALID_TRADABLE_CANDIDATE",
            Self::Rejected { .. } => "REJECTED",
        }
    }

    pub fn reject_reason_str(&self) -> Option<&'static str> {
        match self {
            Self::Rejected { reason, .. } => Some(reason.as_str()),
            Self::ValidTradableCandidate { .. } => None,
        }
    }
}

pub fn compute_window_key(condition_id: &str, rules_hash: u64, end_time_ms: i64) -> String {
    format!("{condition_id}:{rules_hash:016x}:{end_time_ms}")
}
