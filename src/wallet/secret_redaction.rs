use crate::wallet::key_manager::PRIVATE_KEY_ENV;

pub const API_SECRET_ENV: &str = "POLY_SECRET";
pub const API_PASSPHRASE_ENV: &str = "POLY_PASSPHRASE";

const REDACTED_SECRET: &str = "[REDACTED_SECRET]";
const REDACTED_HEX_SECRET: &str = "[REDACTED_HEX_SECRET]";
const REDACTED_ENV_NAME: &str = "[REDACTED_SECRET_NAME]";

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SecretRedactor {
    exact_values: Vec<String>,
}

impl SecretRedactor {
    pub fn new(secret_values: &[&str]) -> Self {
        let exact_values = secret_values
            .iter()
            .filter(|value| !value.is_empty())
            .map(|value| (*value).to_string())
            .collect::<Vec<String>>();
        Self { exact_values }
    }

    pub fn from_env_values<F>(env_lookup: F) -> Self
    where
        F: Fn(&str) -> Option<String>,
    {
        let mut values = Vec::new();
        for name in [PRIVATE_KEY_ENV, API_SECRET_ENV, API_PASSPHRASE_ENV] {
            if let Some(value) = env_lookup(name) {
                if !value.is_empty() {
                    values.push(value);
                }
            }
        }
        let refs = values.iter().map(String::as_str).collect::<Vec<&str>>();
        Self::new(&refs)
    }

    pub fn redact(&self, input: &str) -> String {
        let mut output = input.to_string();
        for secret in &self.exact_values {
            output = output.replace(secret, REDACTED_SECRET);
        }

        output = redact_env_names(&output);
        redact_hex_private_keys(&output)
    }
}

pub fn redact_hex_private_keys(input: &str) -> String {
    let chars = input.chars().collect::<Vec<char>>();
    let mut output = String::with_capacity(input.len());
    let mut index = 0_usize;

    while index < chars.len() {
        if starts_hex_secret_at(&chars, index) {
            output.push_str(REDACTED_HEX_SECRET);
            index += 66;
        } else {
            output.push(chars[index]);
            index += 1;
        }
    }

    output
}

fn redact_env_names(input: &str) -> String {
    let mut output = input.to_string();
    for name in [PRIVATE_KEY_ENV, API_SECRET_ENV, API_PASSPHRASE_ENV] {
        output = output.replace(name, REDACTED_ENV_NAME);
    }
    output
}

fn starts_hex_secret_at(chars: &[char], index: usize) -> bool {
    if index + 66 > chars.len() {
        return false;
    }

    if chars[index] != '0' || chars[index + 1] != 'x' {
        return false;
    }

    chars[index + 2..index + 66]
        .iter()
        .all(|character| character.is_ascii_hexdigit())
}
