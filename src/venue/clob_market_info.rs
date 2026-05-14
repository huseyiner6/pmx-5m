use crate::execution::rate_limited_client::{RestMethod, RestRequest, RestTransport};
use crate::time::monotonic_clock::MonotonicClock;
use crate::venue::raw_endpoint::{RawEndpointClient, RawEndpointError};

pub const CLOB_MARKETS_PATH_PREFIX: &str = "/clob-markets/";

// PDR §7.4 documents these fields from getClobMarketInfo().
// The live /clob-markets/{cid} endpoint does not return them (DOC_LIVE_MISMATCH).
const PDR_MISSING_FEE_FIELDS: &[&str] = &["fd", "tbf", "mbf", "fees_enabled"];

#[derive(Clone, Debug)]
pub struct ClobMarketInfo {
    pub condition_id: String,
    pub mos: i64,
    pub mts: String,
    pub up_token_id: Option<String>,
    pub down_token_id: Option<String>,
    pub seconds_delay: i64,
    pub raw_json: String,
    pub payload_hash: String,
    pub doc_live_mismatch: bool,
    pub mismatch_detail: Option<String>,
}

impl ClobMarketInfo {
    pub fn fnv1a_hash(data: &str) -> String {
        let mut hash: u64 = 0xcbf29ce484222325;
        for byte in data.bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
        format!("fnv1a64:{hash:016x}")
    }
}

pub fn fetch_clob_market_info<T: RestTransport, C: MonotonicClock>(
    client: &RawEndpointClient<T>,
    condition_id: &str,
    clock: &C,
) -> Result<ClobMarketInfo, RawEndpointError> {
    let path = format!("{}{}", CLOB_MARKETS_PATH_PREFIX, condition_id);
    let url = format!("{}{}", client.base_url().trim_end_matches('/'), path);
    let request = RestRequest {
        method: RestMethod::Get,
        url,
    };
    let response = client.execute_raw(&request, clock)?;
    parse_clob_market_info_body(&response.body, condition_id)
        .map_err(|e| RawEndpointError::UnregisteredEndpoint { path: e })
}

pub fn parse_clob_market_info_body(
    body: &str,
    condition_id: &str,
) -> Result<ClobMarketInfo, String> {
    let mos = extract_json_i64(body, "mos").unwrap_or(0);
    let mts = extract_json_number_field(body, "mts").unwrap_or_else(|| "0.01".to_string());
    let sd = extract_json_i64(body, "sd").unwrap_or(0);

    let (up_token_id, down_token_id) = parse_token_array(body);

    let missing_fields: Vec<&str> = PDR_MISSING_FEE_FIELDS
        .iter()
        .filter(|&&f| {
            let key = format!("\"{}\"", f);
            !body.contains(&key)
        })
        .copied()
        .collect();

    let doc_live_mismatch = !missing_fields.is_empty();
    let mismatch_detail = if doc_live_mismatch {
        Some(format!(
            "PDR §7.4 fields absent from live /clob-markets response: {}",
            missing_fields.join(", ")
        ))
    } else {
        None
    };

    let payload_hash = ClobMarketInfo::fnv1a_hash(body);

    Ok(ClobMarketInfo {
        condition_id: condition_id.to_string(),
        mos,
        mts,
        up_token_id,
        down_token_id,
        seconds_delay: sd,
        raw_json: body.to_string(),
        payload_hash,
        doc_live_mismatch,
        mismatch_detail,
    })
}

fn parse_token_array(body: &str) -> (Option<String>, Option<String>) {
    let search = "\"t\":[";
    let bracket_start = match body.find(search) {
        Some(p) => p + search.len() - 1,
        None => return (None, None),
    };

    let array_str = match bracket_slice(body, bracket_start, '[', ']') {
        Some(s) => s,
        None => return (None, None),
    };

    let mut up_token: Option<String> = None;
    let mut down_token: Option<String> = None;
    let mut scan = array_str;

    while let Some(brace_pos) = scan.find('{') {
        let obj = match bracket_slice(scan, brace_pos, '{', '}') {
            Some(s) => s,
            None => break,
        };

        let token_id = extract_json_string_field(obj, "t");
        let outcome = extract_json_string_field(obj, "o");

        if let (Some(tid), Some(out)) = (token_id, outcome) {
            if out.eq_ignore_ascii_case("up") {
                up_token = Some(tid);
            } else if out.eq_ignore_ascii_case("down") {
                down_token = Some(tid);
            }
        }

        let advance = brace_pos + obj.len() + 2;
        if advance >= scan.len() {
            break;
        }
        scan = &scan[advance..];
    }

    (up_token, down_token)
}

pub fn extract_json_string_field(obj: &str, key: &str) -> Option<String> {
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

pub fn extract_json_i64(obj: &str, key: &str) -> Option<i64> {
    let search_key = format!("\"{key}\":");
    let pos = obj.find(&search_key)?;
    let after_colon = obj[pos + search_key.len()..].trim_start_matches(' ');
    if after_colon.starts_with("null") {
        return None;
    }
    let end = after_colon
        .find(|c: char| !c.is_ascii_digit() && c != '-')
        .unwrap_or(after_colon.len());
    after_colon[..end].parse().ok()
}

pub fn extract_json_number_field(obj: &str, key: &str) -> Option<String> {
    let search_key = format!("\"{key}\":");
    let pos = obj.find(&search_key)?;
    let after_colon = obj[pos + search_key.len()..].trim_start_matches(' ');
    if after_colon.starts_with("null") || after_colon.starts_with('"') {
        return None;
    }
    let end = after_colon
        .find(|c: char| !c.is_ascii_digit() && c != '.' && c != '-')
        .unwrap_or(after_colon.len());
    if end == 0 {
        return None;
    }
    Some(after_colon[..end].to_string())
}

pub fn extract_json_i64_field(obj: &str, key: &str) -> Option<i64> {
    extract_json_i64(obj, key)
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
