use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const REAL_ORDER_CONFIRM_ENV: &str = "PMX5M_ALLOW_REAL_ORDERS_EXPLICIT";
pub const REAL_ORDER_CONFIRM_VALUE: &str = "YES_I_ACCEPT_LIVE_ORDER_RISK";

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub mode: ModeConfig,
    pub venue: VenueConfig,
    pub wallet: WalletConfig,
    pub market: MarketConfig,
    pub data: DataConfig,
    pub strategy: StrategyConfig,
    pub sizing: SizingConfig,
    pub time: TimeConfig,
    pub database: DatabaseConfig,
    present_sections: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarketConfig {
    pub target_slug_prefix: String,
    pub min_time_remaining_s: u64,
    pub max_time_remaining_s: u64,
    pub require_market_rules: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModeConfig {
    pub profile: String,
    pub allow_real_orders: bool,
    pub enable_redemption: bool,
    pub enable_dynamic_sizing: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VenueConfig {
    pub clob_base_url: String,
    pub clob_ws_url: String,
    pub rtds_ws_url: String,
    pub use_staging: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WalletConfig {
    pub key_mode: String,
    pub wallet_mode: String,
    pub signature_type: String,
    pub funder_address: String,
    pub signer_address: String,
    pub redact_logs: bool,
}

#[derive(Clone, Debug)]
pub struct DataConfig {
    pub primary_reference: String,
    pub volatility_feed: String,
    pub max_chainlink_age_ms: i64,
    pub max_cex_tick_age_ms: i64,
    pub max_basis_bps: i64,
    pub basis_mid_confidence_multiplier: f64,
    /// Minimum sigma per sqrt(second) — applied as floor in sigma selection formula.
    pub sigma_floor_per_sqrt_second: f64,
}

impl PartialEq for DataConfig {
    fn eq(&self, other: &Self) -> bool {
        self.primary_reference == other.primary_reference
            && self.volatility_feed == other.volatility_feed
            && self.max_chainlink_age_ms == other.max_chainlink_age_ms
            && self.max_cex_tick_age_ms == other.max_cex_tick_age_ms
            && self.max_basis_bps == other.max_basis_bps
            && self.basis_mid_confidence_multiplier.to_bits()
                == other.basis_mid_confidence_multiplier.to_bits()
            && self.sigma_floor_per_sqrt_second.to_bits()
                == other.sigma_floor_per_sqrt_second.to_bits()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct StrategyConfig {
    pub min_edge_per_share: f64,
    pub min_expected_order_ev_usd: f64,
    pub target_edge_per_share: f64,
    pub base_latency_buffer: f64,
    pub model_error_buffer: f64,
    pub settlement_ambiguity_buffer: f64,
    pub default_ambiguous_50_50_probability: f64,
    pub default_refund_probability: f64,
    pub max_slippage: f64,
    pub min_expected_fill_ratio: f64,
    pub book_stability_min: f64,
    pub max_conflict_spread: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SizingConfig {
    pub base_order_usd: f64,
    pub max_order_usd: f64,
    pub max_edge_multiplier: f64,
    pub kelly_fraction_multiplier: f64,
    pub dynamic_sizing_min_settled_fills: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimeConfig {
    pub max_server_offset_ms: i64,
    pub warn_server_offset_ms: i64,
    pub clock_sample_max_age_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatabaseConfig {
    pub path: PathBuf,
    pub wal: bool,
    pub fsync_on_order_state_change: bool,
}

#[derive(Debug)]
pub enum ConfigError {
    Io {
        path: PathBuf,
        source: io::Error,
    },
    Parse {
        line: usize,
        message: String,
    },
    MissingSection {
        section: &'static str,
    },
    MissingKey {
        section: &'static str,
        key: &'static str,
    },
    InvalidValue {
        section: &'static str,
        key: &'static str,
        expected: &'static str,
    },
    RealOrdersRequireExplicitEnv {
        env_var: &'static str,
        required_value: &'static str,
    },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => {
                write!(
                    formatter,
                    "failed to read config at {}: {source}",
                    path.display()
                )
            }
            Self::Parse { line, message } => {
                write!(formatter, "config parse error on line {line}: {message}")
            }
            Self::MissingSection { section } => {
                write!(formatter, "missing required config section [{section}]")
            }
            Self::MissingKey { section, key } => {
                write!(formatter, "missing required config key [{section}].{key}")
            }
            Self::InvalidValue {
                section,
                key,
                expected,
            } => write!(
                formatter,
                "invalid config value for [{section}].{key}; expected {expected}"
            ),
            Self::RealOrdersRequireExplicitEnv {
                env_var,
                required_value,
            } => write!(
                formatter,
                "allow_real_orders=true requires {env_var}={required_value}"
            ),
        }
    }
}

impl std::error::Error for ConfigError {}

impl Config {
    pub fn load_from_path(path: &Path) -> Result<Self, ConfigError> {
        Self::load_from_path_with_env(path, |name| env::var(name).ok())
    }

    pub fn load_from_path_with_env<F>(path: &Path, env_lookup: F) -> Result<Self, ConfigError>
    where
        F: Fn(&str) -> Option<String>,
    {
        let contents = fs::read_to_string(path).map_err(|source| ConfigError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        Self::load_from_str_with_env(&contents, env_lookup)
    }

    pub fn load_from_str_with_env<F>(contents: &str, env_lookup: F) -> Result<Self, ConfigError>
    where
        F: Fn(&str) -> Option<String>,
    {
        let parsed = ParsedToml::parse(contents)?;
        validate_required_schema(&parsed)?;

        let mode = ModeConfig {
            profile: parsed.required_string("mode", "profile")?,
            allow_real_orders: parsed.required_bool("mode", "allow_real_orders")?,
            enable_redemption: parsed.required_bool("mode", "enable_redemption")?,
            enable_dynamic_sizing: parsed.required_bool("mode", "enable_dynamic_sizing")?,
        };

        if mode.allow_real_orders {
            let confirmed = match env_lookup(REAL_ORDER_CONFIRM_ENV) {
                Some(value) => value == REAL_ORDER_CONFIRM_VALUE,
                None => false,
            };
            if !confirmed {
                return Err(ConfigError::RealOrdersRequireExplicitEnv {
                    env_var: REAL_ORDER_CONFIRM_ENV,
                    required_value: REAL_ORDER_CONFIRM_VALUE,
                });
            }
        }

        let venue = VenueConfig {
            clob_base_url: parsed.required_string("venue", "clob_base_url")?,
            clob_ws_url: parsed.required_string("venue", "clob_ws_url")?,
            rtds_ws_url: parsed.required_string("venue", "rtds_ws_url")?,
            use_staging: parsed.required_bool("venue", "use_staging")?,
        };

        let market = MarketConfig {
            target_slug_prefix: parsed.required_string("market", "target_slug_prefix")?,
            min_time_remaining_s: parsed.required_u64("market", "min_time_remaining_s")?,
            max_time_remaining_s: parsed.required_u64("market", "max_time_remaining_s")?,
            require_market_rules: parsed.required_bool("market", "require_market_rules")?,
        };

        let wallet = WalletConfig {
            key_mode: parsed.required_string("wallet", "key_mode")?,
            wallet_mode: parsed.required_string("wallet", "wallet_mode")?,
            signature_type: parsed.required_string("wallet", "signature_type")?,
            funder_address: parsed.required_string("wallet", "funder_address")?,
            signer_address: parsed.required_string("wallet", "signer_address")?,
            redact_logs: parsed.required_bool("wallet", "redact_logs")?,
        };

        let data = DataConfig {
            primary_reference: parsed.required_string("data", "primary_reference")?,
            volatility_feed: parsed.required_string("data", "volatility_feed")?,
            max_chainlink_age_ms: parsed.required_u64("data", "max_chainlink_age_ms")? as i64,
            max_cex_tick_age_ms: parsed.required_u64("data", "max_cex_tick_age_ms")? as i64,
            max_basis_bps: parsed.required_i64("data", "max_basis_bps")?,
            basis_mid_confidence_multiplier: required_f64(
                &parsed,
                "data",
                "basis_mid_confidence_multiplier",
            )?,
            sigma_floor_per_sqrt_second: required_f64(
                &parsed,
                "data",
                "sigma_floor_per_sqrt_second",
            )?,
        };

        let strategy = StrategyConfig {
            min_edge_per_share: required_f64(&parsed, "strategy", "min_edge_per_share")?,
            min_expected_order_ev_usd: required_f64(
                &parsed,
                "strategy",
                "min_expected_order_ev_usd",
            )?,
            target_edge_per_share: required_f64(&parsed, "strategy", "target_edge_per_share")?,
            base_latency_buffer: required_f64(&parsed, "strategy", "base_latency_buffer")?,
            model_error_buffer: required_f64(&parsed, "strategy", "model_error_buffer")?,
            settlement_ambiguity_buffer: required_f64(
                &parsed,
                "strategy",
                "settlement_ambiguity_buffer",
            )?,
            default_ambiguous_50_50_probability: required_f64(
                &parsed,
                "strategy",
                "default_ambiguous_50_50_probability",
            )?,
            default_refund_probability: required_f64(
                &parsed,
                "strategy",
                "default_refund_probability",
            )?,
            max_slippage: required_f64(&parsed, "strategy", "max_slippage")?,
            min_expected_fill_ratio: required_f64(&parsed, "strategy", "min_expected_fill_ratio")?,
            book_stability_min: required_f64(&parsed, "strategy", "book_stability_min")?,
            max_conflict_spread: required_f64(&parsed, "strategy", "max_conflict_spread")?,
        };

        let sizing = SizingConfig {
            base_order_usd: required_f64(&parsed, "sizing", "base_order_usd")?,
            max_order_usd: required_f64(&parsed, "sizing", "max_order_usd")?,
            max_edge_multiplier: required_f64(&parsed, "sizing", "max_edge_multiplier")?,
            kelly_fraction_multiplier: required_f64(
                &parsed,
                "sizing",
                "kelly_fraction_multiplier",
            )?,
            dynamic_sizing_min_settled_fills: parsed
                .required_u64("sizing", "dynamic_sizing_min_settled_fills")?,
        };

        let time = TimeConfig {
            max_server_offset_ms: parsed.required_i64("time", "max_server_offset_ms")?,
            warn_server_offset_ms: parsed.required_i64("time", "warn_server_offset_ms")?,
            clock_sample_max_age_ms: parsed.required_i64("time", "clock_sample_max_age_ms")?,
        };

        let database = DatabaseConfig {
            path: PathBuf::from(parsed.required_string("database", "path")?),
            wal: parsed.required_bool("database", "wal")?,
            fsync_on_order_state_change: parsed
                .required_bool("database", "fsync_on_order_state_change")?,
        };

        Ok(Self {
            mode,
            venue,
            wallet,
            market,
            data,
            strategy,
            sizing,
            time,
            database,
            present_sections: parsed.section_names(),
        })
    }

    pub fn has_section(&self, section: &str) -> bool {
        self.present_sections.contains(section)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum TomlValue {
    String(String),
    Bool(bool),
    Integer(i64),
    Decimal(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ParsedToml {
    sections: BTreeMap<String, BTreeMap<String, TomlValue>>,
}

impl ParsedToml {
    fn parse(contents: &str) -> Result<Self, ConfigError> {
        let mut sections: BTreeMap<String, BTreeMap<String, TomlValue>> = BTreeMap::new();
        let mut current_section: Option<String> = None;

        for (index, original_line) in contents.lines().enumerate() {
            let line_number = index + 1;
            let line = strip_comment(original_line).trim().to_string();
            if line.is_empty() {
                continue;
            }

            if line.starts_with('[') {
                if !line.ends_with(']') {
                    return Err(ConfigError::Parse {
                        line: line_number,
                        message: "section header must end with ]".to_string(),
                    });
                }
                let name = line
                    .trim_start_matches('[')
                    .trim_end_matches(']')
                    .trim()
                    .to_string();
                if name.is_empty() {
                    return Err(ConfigError::Parse {
                        line: line_number,
                        message: "section name cannot be empty".to_string(),
                    });
                }
                sections.entry(name.clone()).or_default();
                current_section = Some(name);
                continue;
            }

            let section = current_section
                .as_ref()
                .ok_or_else(|| ConfigError::Parse {
                    line: line_number,
                    message: "key-value pair appears before any section".to_string(),
                })?
                .clone();

            let (key, value) = line.split_once('=').ok_or_else(|| ConfigError::Parse {
                line: line_number,
                message: "expected key = value".to_string(),
            })?;

            let key = key.trim();
            if key.is_empty() {
                return Err(ConfigError::Parse {
                    line: line_number,
                    message: "key cannot be empty".to_string(),
                });
            }

            let value = parse_value(value.trim(), line_number)?;
            sections
                .entry(section)
                .or_default()
                .insert(key.to_string(), value);
        }

        Ok(Self { sections })
    }

    fn section_names(&self) -> BTreeSet<String> {
        self.sections.keys().cloned().collect()
    }

    fn required_string(
        &self,
        section: &'static str,
        key: &'static str,
    ) -> Result<String, ConfigError> {
        match self.required_value(section, key)? {
            TomlValue::String(value) => Ok(value.clone()),
            _ => Err(ConfigError::InvalidValue {
                section,
                key,
                expected: "string",
            }),
        }
    }

    fn required_bool(&self, section: &'static str, key: &'static str) -> Result<bool, ConfigError> {
        match self.required_value(section, key)? {
            TomlValue::Bool(value) => Ok(*value),
            _ => Err(ConfigError::InvalidValue {
                section,
                key,
                expected: "boolean",
            }),
        }
    }

    fn required_u64(&self, section: &'static str, key: &'static str) -> Result<u64, ConfigError> {
        match self.required_value(section, key)? {
            TomlValue::Integer(value) if *value >= 0 => Ok(*value as u64),
            _ => Err(ConfigError::InvalidValue {
                section,
                key,
                expected: "non-negative integer",
            }),
        }
    }

    fn required_i64(&self, section: &'static str, key: &'static str) -> Result<i64, ConfigError> {
        match self.required_value(section, key)? {
            TomlValue::Integer(value) => Ok(*value),
            _ => Err(ConfigError::InvalidValue {
                section,
                key,
                expected: "integer",
            }),
        }
    }

    fn required_decimal_text(
        &self,
        section: &'static str,
        key: &'static str,
    ) -> Result<String, ConfigError> {
        match self.required_value(section, key)? {
            TomlValue::Integer(value) => Ok(value.to_string()),
            TomlValue::Decimal(value) => Ok(value.clone()),
            _ => Err(ConfigError::InvalidValue {
                section,
                key,
                expected: "decimal number",
            }),
        }
    }

    fn required_value(
        &self,
        section: &'static str,
        key: &'static str,
    ) -> Result<&TomlValue, ConfigError> {
        let section_values = self
            .sections
            .get(section)
            .ok_or(ConfigError::MissingSection { section })?;
        section_values
            .get(key)
            .ok_or(ConfigError::MissingKey { section, key })
    }
}

fn validate_required_schema(parsed: &ParsedToml) -> Result<(), ConfigError> {
    for section in REQUIRED_SECTIONS.iter().copied() {
        if !parsed.sections.contains_key(section) {
            return Err(ConfigError::MissingSection { section });
        }
    }

    parsed.required_string("mode", "profile")?;
    parsed.required_bool("mode", "allow_real_orders")?;
    parsed.required_bool("mode", "enable_redemption")?;
    parsed.required_bool("mode", "enable_dynamic_sizing")?;

    parsed.required_string("venue", "clob_base_url")?;
    parsed.required_string("venue", "clob_ws_url")?;
    parsed.required_string("venue", "rtds_ws_url")?;
    parsed.required_bool("venue", "use_staging")?;

    parsed.required_string("wallet", "key_mode")?;
    parsed.required_string("wallet", "wallet_mode")?;
    parsed.required_string("wallet", "signature_type")?;
    parsed.required_string("wallet", "funder_address")?;
    parsed.required_string("wallet", "signer_address")?;
    parsed.required_bool("wallet", "redact_logs")?;

    parsed.required_string("market", "target_slug_prefix")?;
    parsed.required_u64("market", "min_time_remaining_s")?;
    parsed.required_u64("market", "max_time_remaining_s")?;
    parsed.required_decimal_text("market", "allow_late_window_if_edge_cents")?;
    parsed.required_bool("market", "require_market_rules")?;

    parsed.required_string("data", "primary_reference")?;
    parsed.required_string("data", "volatility_feed")?;
    parsed.required_u64("data", "max_chainlink_age_ms")?;
    parsed.required_u64("data", "max_cex_tick_age_ms")?;
    parsed.required_i64("data", "max_basis_bps")?;
    parsed.required_decimal_text("data", "basis_mid_confidence_multiplier")?;
    parsed.required_decimal_text("data", "sigma_floor_per_sqrt_second")?;

    parsed.required_u64("latency", "max_median_rest_rtt_ms")?;
    parsed.required_u64("latency", "max_p95_rest_rtt_ms")?;
    parsed.required_u64("latency", "max_ws_gap_p95_ms")?;
    parsed.required_u64("latency", "max_decision_to_submit_ms")?;
    parsed.required_u64("latency", "max_submit_to_ack_ms")?;

    parsed.required_u64("time", "max_server_offset_ms")?;
    parsed.required_u64("time", "warn_server_offset_ms")?;
    parsed.required_u64("time", "clock_sample_max_age_ms")?;

    parsed.required_decimal_text("strategy", "min_edge_per_share")?;
    parsed.required_decimal_text("strategy", "min_expected_order_ev_usd")?;
    parsed.required_decimal_text("strategy", "target_edge_per_share")?;
    parsed.required_decimal_text("strategy", "base_latency_buffer")?;
    parsed.required_decimal_text("strategy", "model_error_buffer")?;
    parsed.required_decimal_text("strategy", "settlement_ambiguity_buffer")?;
    parsed.required_decimal_text("strategy", "default_ambiguous_50_50_probability")?;
    parsed.required_decimal_text("strategy", "default_refund_probability")?;
    parsed.required_decimal_text("strategy", "max_slippage")?;
    parsed.required_decimal_text("strategy", "min_expected_fill_ratio")?;
    parsed.required_decimal_text("strategy", "book_stability_min")?;
    parsed.required_decimal_text("strategy", "max_conflict_spread")?;

    parsed.required_string("execution", "order_type")?;
    parsed.required_bool("execution", "one_order_per_window")?;
    parsed.required_bool("execution", "no_top_up_after_partial")?;
    parsed.required_u64("execution", "order_timeout_ms")?;

    parsed.required_decimal_text("sizing", "base_order_usd")?;
    parsed.required_decimal_text("sizing", "max_order_usd")?;
    parsed.required_decimal_text("sizing", "max_edge_multiplier")?;
    parsed.required_decimal_text("sizing", "kelly_fraction_multiplier")?;
    parsed.required_u64("sizing", "dynamic_sizing_min_settled_fills")?;

    parsed.required_decimal_text("risk", "max_daily_loss_usd")?;
    parsed.required_decimal_text("risk", "max_open_unresolved_usd")?;
    parsed.required_decimal_text("risk", "max_net_directional_exposure_usd")?;
    parsed.required_decimal_text("risk", "max_gross_btc_exposure_usd")?;
    parsed.required_u64("risk", "max_same_side_consecutive_positions")?;
    parsed.required_decimal_text("risk", "max_total_dust_exposure_usd")?;
    parsed.required_u64("risk", "max_dust_positions_per_day")?;
    parsed.required_u64("risk", "max_orders_per_day")?;
    parsed.required_bool("risk", "halt_on_unknown_order")?;

    parsed.required_u64("live_canary", "max_orders_day_1")?;
    parsed.required_u64("live_canary", "max_live_canary_orders_before_manual_review")?;

    parsed.required_u64("rate_limits", "public_rest_rps")?;
    parsed.required_u64("rate_limits", "private_rest_rps")?;
    parsed.required_u64("rate_limits", "burst_capacity")?;
    parsed.required_u64("rate_limits", "max_read_retries")?;
    parsed.required_u64("rate_limits", "max_order_retries")?;

    parsed.required_string("database", "path")?;
    parsed.required_bool("database", "wal")?;
    parsed.required_bool("database", "fsync_on_order_state_change")?;

    Ok(())
}

fn required_f64(
    parsed: &ParsedToml,
    section: &'static str,
    key: &'static str,
) -> Result<f64, ConfigError> {
    let text = parsed.required_decimal_text(section, key)?;
    text.parse().map_err(|_| ConfigError::InvalidValue {
        section,
        key,
        expected: "decimal number",
    })
}

const REQUIRED_SECTIONS: &[&str] = &[
    "mode",
    "venue",
    "wallet",
    "market",
    "data",
    "latency",
    "time",
    "strategy",
    "execution",
    "sizing",
    "risk",
    "live_canary",
    "rate_limits",
    "database",
];

fn parse_value(value: &str, line: usize) -> Result<TomlValue, ConfigError> {
    if value.starts_with('"') {
        if !value.ends_with('"') || value.len() < 2 {
            return Err(ConfigError::Parse {
                line,
                message: "unterminated string".to_string(),
            });
        }
        return Ok(TomlValue::String(value[1..value.len() - 1].to_string()));
    }

    match value {
        "true" => return Ok(TomlValue::Bool(true)),
        "false" => return Ok(TomlValue::Bool(false)),
        _ => {}
    }

    if value.contains('.') {
        if is_decimal_text(value) {
            return Ok(TomlValue::Decimal(value.to_string()));
        }
        return Err(ConfigError::Parse {
            line,
            message: "invalid decimal number".to_string(),
        });
    }

    let integer = value.parse::<i64>().map_err(|_| ConfigError::Parse {
        line,
        message: "unsupported value type".to_string(),
    })?;
    Ok(TomlValue::Integer(integer))
}

fn strip_comment(line: &str) -> String {
    let mut stripped = String::with_capacity(line.len());
    let mut in_string = false;
    let mut escaped = false;

    for character in line.chars() {
        if character == '\\' && in_string {
            escaped = !escaped;
            stripped.push(character);
            continue;
        }

        if character == '"' && !escaped {
            in_string = !in_string;
        }

        if character == '#' && !in_string {
            break;
        }

        stripped.push(character);
        escaped = false;
    }

    stripped
}

fn is_decimal_text(value: &str) -> bool {
    let mut dot_count = 0_u8;
    let mut digit_count = 0_u8;

    for (index, character) in value.chars().enumerate() {
        if character == '-' && index == 0 {
            continue;
        }
        if character == '.' {
            dot_count = dot_count.saturating_add(1);
            continue;
        }
        if character.is_ascii_digit() {
            digit_count = digit_count.saturating_add(1);
            continue;
        }
        return false;
    }

    dot_count == 1 && digit_count > 0
}
