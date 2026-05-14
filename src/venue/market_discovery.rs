use crate::execution::rate_limited_client::{RestMethod, RestRequest, RestTransport};
use crate::time::monotonic_clock::MonotonicClock;
use crate::venue::market_rules::{MarketCandidate, MarketRules, MarketVerdict};
use crate::venue::raw_endpoint::{RawEndpointClient, RawEndpointError, TypedRawEndpoint};
use std::fmt;

pub const MARKETS_PATH: &str = "/markets";

#[derive(Clone, Debug)]
pub struct MarketsPage {
    pub markets: Vec<RawMarket>,
    pub next_cursor: String,
}

#[derive(Clone, Debug)]
pub struct RawMarket {
    pub market_slug: String,
    pub condition_id: String,
    pub end_date_iso: Option<String>,
    pub end_time_ms: Option<i64>,
    pub active: bool,
    pub tokens: Vec<(String, String)>,
    pub raw_json: String,
}

impl RawMarket {
    pub fn to_candidate(&self) -> MarketCandidate {
        let condition_id = if self.condition_id.is_empty() {
            None
        } else {
            Some(self.condition_id.clone())
        };
        MarketCandidate {
            market_slug: self.market_slug.clone(),
            condition_id,
            tokens: self.tokens.clone(),
            end_time_ms: self.end_time_ms,
            active: self.active,
        }
    }

    pub fn payload_hash(&self) -> String {
        let mut hash: u64 = 0xcbf29ce484222325;
        for byte in self.raw_json.bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
        format!("fnv1a64:{hash:016x}")
    }
}

#[derive(Clone, Debug)]
pub struct DiscoveryResult {
    pub verdict: MarketVerdict,
    pub raw_market: RawMarket,
}

#[derive(Clone, Debug, Default)]
pub struct MarketsEndpoint {
    pub limit: u32,
}

impl TypedRawEndpoint for MarketsEndpoint {
    type Response = MarketsPage;

    fn method(&self) -> RestMethod {
        RestMethod::Get
    }

    fn path(&self) -> &'static str {
        MARKETS_PATH
    }

    fn parse_response(&self, body: &str, _rtt_ms: i64) -> Result<Self::Response, RawEndpointError> {
        parse_markets_page(body).map_err(|e| RawEndpointError::UnregisteredEndpoint {
            path: e.to_string(),
        })
    }
}

impl MarketsEndpoint {
    pub fn with_limit(limit: u32) -> Self {
        Self { limit }
    }

    fn query_path(&self) -> String {
        format!("{}?active=true&limit={}", MARKETS_PATH, self.limit)
    }
}

pub fn discover_candidates<T: RestTransport, C: MonotonicClock>(
    client: &RawEndpointClient<T>,
    rules: &MarketRules,
    clock: &C,
    now_ms: i64,
    limit: u32,
) -> Result<Vec<DiscoveryResult>, RawEndpointError> {
    let endpoint = MarketsEndpoint::with_limit(limit);
    let query = endpoint.query_path();
    let request = RestRequest {
        method: RestMethod::Get,
        url: build_markets_url(client.base_url(), &query)?,
    };
    let response = client.execute_raw(&request, clock)?;

    if let Some(error) = crate::venue::error_map::map_status(response.status_code) {
        return Err(RawEndpointError::Venue(error));
    }

    let page =
        parse_markets_page(&response.body).map_err(|e| RawEndpointError::UnregisteredEndpoint {
            path: e.to_string(),
        })?;

    let results = page
        .markets
        .into_iter()
        .map(|raw| {
            let candidate = raw.to_candidate();
            let verdict = rules.evaluate(&candidate, now_ms);
            DiscoveryResult {
                verdict,
                raw_market: raw,
            }
        })
        .collect();

    Ok(results)
}

fn build_markets_url(base_url: &str, query_path: &str) -> Result<String, RawEndpointError> {
    let base = base_url.trim_end_matches('/');
    if !query_path.starts_with(MARKETS_PATH) {
        return Err(RawEndpointError::UnregisteredEndpoint {
            path: query_path.to_string(),
        });
    }
    Ok(format!("{base}{query_path}"))
}

#[derive(Debug)]
pub enum ParseError {
    MissingDataArray,
    InvalidUtf8,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingDataArray => write!(f, "markets response missing data array"),
            Self::InvalidUtf8 => write!(f, "markets response invalid UTF-8"),
        }
    }
}

pub fn parse_markets_page(body: &str) -> Result<MarketsPage, ParseError> {
    let next_cursor = extract_json_string_field(body, "next_cursor").unwrap_or_default();

    let data_start = body
        .find("\"data\":[")
        .ok_or(ParseError::MissingDataArray)?;
    let array_open = data_start + "\"data\":".len();
    let array_contents =
        bracket_slice(body, array_open, '[', ']').ok_or(ParseError::MissingDataArray)?;

    let markets = split_json_objects(array_contents)
        .filter_map(parse_raw_market)
        .collect();

    Ok(MarketsPage {
        markets,
        next_cursor,
    })
}

pub fn parse_raw_market(obj: &str) -> Option<RawMarket> {
    let market_slug = extract_json_string_field(obj, "market_slug")?;
    let condition_id = extract_json_string_field(obj, "condition_id").unwrap_or_default();
    let end_date_iso_opt = extract_json_string_field(obj, "end_date_iso");
    let end_time_ms = end_date_iso_opt.as_deref().and_then(iso8601_to_unix_ms);
    let active = extract_json_bool_field(obj, "active").unwrap_or(false);
    let tokens = extract_tokens(obj);

    Some(RawMarket {
        market_slug,
        condition_id,
        end_date_iso: end_date_iso_opt,
        end_time_ms,
        active,
        tokens,
        raw_json: obj.to_string(),
    })
}

fn extract_tokens(obj: &str) -> Vec<(String, String)> {
    let search = "\"tokens\":[";
    let pos = match obj.find(search) {
        Some(p) => p + search.len() - 1,
        None => return vec![],
    };
    let array_str = match bracket_slice(obj, pos, '[', ']') {
        Some(s) => s,
        None => return vec![],
    };

    split_json_objects(array_str)
        .filter_map(|token_obj| {
            let token_id = extract_json_string_field(token_obj, "token_id")?;
            let outcome = extract_json_string_field(token_obj, "outcome")?;
            Some((token_id, outcome))
        })
        .collect()
}

fn extract_json_string_field(obj: &str, key: &str) -> Option<String> {
    let search_key = format!("\"{key}\":");
    let pos = obj.find(&search_key)?;
    let after_colon = obj[pos + search_key.len()..].trim_start_matches(' ');

    if after_colon.starts_with("null") {
        return None;
    }
    if !after_colon.starts_with('"') {
        return None;
    }

    let inner = &after_colon[1..];
    let mut result = String::new();
    let mut escaped = false;
    for ch in inner.chars() {
        if escaped {
            match ch {
                '"' | '\\' | '/' => result.push(ch),
                'n' => result.push('\n'),
                'r' => result.push('\r'),
                't' => result.push('\t'),
                _ => {
                    result.push('\\');
                    result.push(ch);
                }
            }
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            return Some(result);
        } else {
            result.push(ch);
        }
    }
    None
}

fn extract_json_bool_field(obj: &str, key: &str) -> Option<bool> {
    let search_key = format!("\"{key}\":");
    let pos = obj.find(&search_key)?;
    let after_colon = obj[pos + search_key.len()..].trim_start_matches(' ');
    if after_colon.starts_with("true") {
        Some(true)
    } else if after_colon.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

fn bracket_slice(s: &str, open_pos: usize, open: char, close: char) -> Option<&str> {
    let bytes = s.as_bytes();
    if open_pos >= bytes.len() || bytes[open_pos] != open as u8 {
        return None;
    }
    let mut depth = 0i32;
    for (i, &b) in bytes[open_pos..].iter().enumerate() {
        if b == open as u8 {
            depth += 1;
        } else if b == close as u8 {
            depth -= 1;
            if depth == 0 {
                return Some(&s[open_pos + 1..open_pos + i]);
            }
        }
    }
    None
}

fn split_json_objects(array_contents: &str) -> impl Iterator<Item = &str> {
    SplitJsonObjects {
        src: array_contents,
        pos: 0,
    }
}

struct SplitJsonObjects<'a> {
    src: &'a str,
    pos: usize,
}

impl<'a> Iterator for SplitJsonObjects<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<Self::Item> {
        let bytes = self.src.as_bytes();
        let start_rel = bytes[self.pos..].iter().position(|&b| b == b'{')?;
        let start = self.pos + start_rel;
        let mut depth = 0i32;
        for (i, &b) in bytes[start..].iter().enumerate() {
            if b == b'{' {
                depth += 1;
            } else if b == b'}' {
                depth -= 1;
                if depth == 0 {
                    let end = start + i + 1;
                    self.pos = end;
                    return Some(&self.src[start..end]);
                }
            }
        }
        None
    }
}

pub fn iso8601_to_unix_ms(s: &str) -> Option<i64> {
    let s = s.strip_suffix('Z').unwrap_or(s);
    let t_pos = s.find('T')?;
    let date_str = &s[..t_pos];
    let time_str = &s[t_pos + 1..];

    let mut dp = date_str.splitn(3, '-');
    let year: i32 = dp.next()?.parse().ok()?;
    let month: u32 = dp.next()?.parse().ok()?;
    let day: u32 = dp.next()?.parse().ok()?;

    let mut tp = time_str.splitn(3, ':');
    let hour: i64 = tp.next()?.parse().ok()?;
    let minute: i64 = tp.next()?.parse().ok()?;
    let sec_str = tp.next().unwrap_or("0");
    let second: i64 = sec_str
        .find('.')
        .map(|dot| &sec_str[..dot])
        .unwrap_or(sec_str)
        .parse()
        .ok()?;

    let days = days_from_ymd(year, month, day)?;
    let total_seconds = days * 86400 + hour * 3600 + minute * 60 + second;
    Some(total_seconds * 1000)
}

fn days_from_ymd(year: i32, month: u32, day: u32) -> Option<i64> {
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let y = i64::from(year);
    let base = y - 1;
    let leap_days = base / 4 - base / 100 + base / 400 - (1969 / 4 - 1969 / 100 + 1969 / 400);
    let month_days: [i64; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let is_leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let mut days_in_year = 0i64;
    for (m, &days) in month_days.iter().enumerate().take(month as usize - 1) {
        days_in_year += days;
        if m == 1 && is_leap {
            days_in_year += 1;
        }
    }
    days_in_year += i64::from(day) - 1;
    Some((y - 1970) * 365 + leap_days + days_in_year)
}
