use crate::venue::clob_market_info::ClobMarketInfo;
use std::fmt;

#[derive(Clone, Debug, PartialEq)]
pub struct PriceLevel {
    pub price: f64,
    pub size: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OrderbookSnapshot {
    pub token_id: String,
    pub bids: Vec<PriceLevel>,
    pub asks: Vec<PriceLevel>,
    pub observed_at_ms: Option<i64>,
    pub raw_payload_hash: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OrderbookParseError {
    MissingTokenId,
    MissingBids,
    MissingAsks,
    InvalidLevel,
}

impl fmt::Display for OrderbookParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingTokenId => write!(formatter, "orderbook snapshot missing token_id"),
            Self::MissingBids => write!(formatter, "orderbook snapshot missing bids"),
            Self::MissingAsks => write!(formatter, "orderbook snapshot missing asks"),
            Self::InvalidLevel => write!(formatter, "orderbook snapshot contains invalid level"),
        }
    }
}

impl std::error::Error for OrderbookParseError {}

impl OrderbookSnapshot {
    pub fn best_ask(&self) -> Option<f64> {
        self.asks.first().map(|level| level.price)
    }

    pub fn best_bid(&self) -> Option<f64> {
        self.bids.first().map(|level| level.price)
    }

    pub fn ask_depth_within_price(&self, max_price: f64) -> f64 {
        self.asks
            .iter()
            .filter(|level| level.price <= max_price)
            .map(|level| level.size)
            .sum()
    }
}

pub fn parse_orderbook_snapshot(body: &str) -> Result<OrderbookSnapshot, OrderbookParseError> {
    let token_id = extract_string_field(body, "token_id")
        .or_else(|| extract_string_field(body, "asset_id"))
        .ok_or(OrderbookParseError::MissingTokenId)?;
    let bids = parse_side(body, "bids").map_err(|_| OrderbookParseError::MissingBids)?;
    let asks = parse_side(body, "asks").map_err(|_| OrderbookParseError::MissingAsks)?;
    if bids.iter().any(invalid_level) || asks.iter().any(invalid_level) {
        return Err(OrderbookParseError::InvalidLevel);
    }

    let mut sorted_bids = bids;
    sorted_bids.sort_by(|left, right| right.price.total_cmp(&left.price));
    let mut sorted_asks = asks;
    sorted_asks.sort_by(|left, right| left.price.total_cmp(&right.price));

    Ok(OrderbookSnapshot {
        token_id,
        bids: sorted_bids,
        asks: sorted_asks,
        observed_at_ms: extract_i64_field(body, "observed_at_ms"),
        raw_payload_hash: ClobMarketInfo::fnv1a_hash(body),
    })
}

fn invalid_level(level: &PriceLevel) -> bool {
    !level.price.is_finite() || !level.size.is_finite() || level.price <= 0.0 || level.size <= 0.0
}

fn parse_side(body: &str, key: &str) -> Result<Vec<PriceLevel>, ()> {
    let array = array_slice(body, key).ok_or(())?;
    let mut levels = Vec::new();
    for object in split_json_objects(array) {
        let price = extract_number_or_string_field(object, "price").ok_or(())?;
        let size = extract_number_or_string_field(object, "size").ok_or(())?;
        let parsed_price = price.parse::<f64>().map_err(|_| ())?;
        let parsed_size = size.parse::<f64>().map_err(|_| ())?;
        levels.push(PriceLevel {
            price: parsed_price,
            size: parsed_size,
        });
    }
    if levels.is_empty() {
        Err(())
    } else {
        Ok(levels)
    }
}

fn array_slice<'a>(body: &'a str, key: &str) -> Option<&'a str> {
    let search = format!("\"{key}\"");
    let pos = body.find(&search)?;
    let after_key = &body[pos + search.len()..];
    let colon = after_key.find(':')?;
    let after_colon = &after_key[colon + 1..];
    let bracket = after_colon.find('[')?;
    let open = pos + search.len() + colon + 1 + bracket;
    bracket_slice(body, open, '[', ']')
}

fn split_json_objects(array: &str) -> impl Iterator<Item = &str> {
    JsonObjectIter {
        input: array,
        cursor: 0,
    }
}

struct JsonObjectIter<'a> {
    input: &'a str,
    cursor: usize,
}

impl<'a> Iterator for JsonObjectIter<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<Self::Item> {
        let rest = &self.input[self.cursor..];
        let rel_open = rest.find('{')?;
        let open = self.cursor + rel_open;
        let object = bracket_slice(self.input, open, '{', '}')?;
        let close = open + object.len() + 2;
        self.cursor = close;
        Some(object)
    }
}

fn bracket_slice(s: &str, open_pos: usize, open: char, close: char) -> Option<&str> {
    let bytes = s.as_bytes();
    if open_pos >= bytes.len() || bytes[open_pos] != open as u8 {
        return None;
    }
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escaped = false;
    for (index, byte) in bytes[open_pos..].iter().enumerate() {
        let ch = *byte as char;
        if escaped {
            escaped = false;
            continue;
        }
        if in_string && ch == '\\' {
            escaped = true;
            continue;
        }
        if ch == '"' {
            in_string = !in_string;
            continue;
        }
        if in_string {
            continue;
        }
        if ch == open {
            depth += 1;
        } else if ch == close {
            depth -= 1;
            if depth == 0 {
                return Some(&s[open_pos + 1..open_pos + index]);
            }
        }
    }
    None
}

fn extract_string_field(obj: &str, key: &str) -> Option<String> {
    let search_key = format!("\"{key}\":");
    let pos = obj.find(&search_key)?;
    let after_colon = obj[pos + search_key.len()..].trim_start_matches(' ');
    if !after_colon.starts_with('"') {
        return None;
    }
    let inner = &after_colon[1..];
    let mut result = String::new();
    let mut escaped = false;
    for ch in inner.chars() {
        if escaped {
            result.push(ch);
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

fn extract_number_or_string_field(obj: &str, key: &str) -> Option<String> {
    if let Some(value) = extract_string_field(obj, key) {
        return Some(value);
    }
    let search_key = format!("\"{key}\":");
    let pos = obj.find(&search_key)?;
    let after_colon = obj[pos + search_key.len()..].trim_start_matches(' ');
    let end = after_colon
        .find(|c: char| !c.is_ascii_digit() && c != '.' && c != '-')
        .unwrap_or(after_colon.len());
    if end == 0 {
        None
    } else {
        Some(after_colon[..end].to_string())
    }
}

fn extract_i64_field(obj: &str, key: &str) -> Option<i64> {
    let search_key = format!("\"{key}\":");
    let pos = obj.find(&search_key)?;
    let after_colon = obj[pos + search_key.len()..].trim_start_matches(' ');
    let end = after_colon
        .find(|c: char| !c.is_ascii_digit() && c != '-')
        .unwrap_or(after_colon.len());
    after_colon[..end].parse::<i64>().ok()
}
