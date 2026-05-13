use crate::wallet::secret_redaction::SecretRedactor;
use std::fmt;

pub const PRIVATE_KEY_ENV: &str = "POLYMARKET_PRIVATE_KEY";

#[derive(Clone, Eq, PartialEq)]
pub struct SecretString {
    bytes: Vec<u8>,
}

impl SecretString {
    pub fn new(value: String) -> Self {
        Self {
            bytes: value.into_bytes(),
        }
    }

    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    fn as_str(&self) -> Result<&str, KeyManagerError> {
        std::str::from_utf8(&self.bytes).map_err(|_| KeyManagerError::InvalidPrivateKey {
            reason: "PRIVATE_KEY_NOT_UTF8",
        })
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("SecretString")
            .field(&"[REDACTED]")
            .finish()
    }
}

impl Drop for SecretString {
    fn drop(&mut self) {
        for byte in &mut self.bytes {
            *byte = 0;
        }
    }
}

#[derive(Clone, Eq, PartialEq)]
pub struct KeyManager {
    l1_private_key: SecretString,
}

impl KeyManager {
    pub fn load_from_env() -> Result<Self, KeyManagerError> {
        Self::load_from_env_with(|name| std::env::var(name).ok())
    }

    pub fn load_from_env_with<F>(env_lookup: F) -> Result<Self, KeyManagerError>
    where
        F: Fn(&str) -> Option<String>,
    {
        tracing::debug!("key_manager_load_start key_kind=l1_private_key");

        let raw_private_key = match env_lookup(PRIVATE_KEY_ENV) {
            Some(value) => value,
            None => {
                tracing::debug!("key_manager_load_failed reason=missing_private_key");
                return Err(KeyManagerError::MissingPrivateKey);
            }
        };

        if !is_valid_private_key(&raw_private_key) {
            tracing::debug!("key_manager_load_failed reason=invalid_private_key");
            return Err(KeyManagerError::InvalidPrivateKey {
                reason: "EXPECTED_0X_PREFIXED_32_BYTE_HEX",
            });
        }

        tracing::debug!("key_manager_load_success key_kind=l1_private_key");
        Ok(Self {
            l1_private_key: SecretString::new(raw_private_key),
        })
    }

    pub fn private_key_len(&self) -> usize {
        self.l1_private_key.len()
    }

    pub fn redactor(&self) -> Result<SecretRedactor, KeyManagerError> {
        Ok(SecretRedactor::new(&[self.l1_private_key.as_str()?]))
    }
}

impl fmt::Debug for KeyManager {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("KeyManager")
            .field("l1_private_key", &"[REDACTED]")
            .finish()
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum KeyManagerError {
    MissingPrivateKey,
    InvalidPrivateKey { reason: &'static str },
}

impl KeyManagerError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::MissingPrivateKey => "MISSING_PRIVATE_KEY",
            Self::InvalidPrivateKey { .. } => "INVALID_PRIVATE_KEY",
        }
    }

    pub fn safe_message(&self) -> &'static str {
        match self {
            Self::MissingPrivateKey => "private key is not configured",
            Self::InvalidPrivateKey { .. } => "private key is invalid",
        }
    }
}

impl fmt::Display for KeyManagerError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.safe_message())
    }
}

impl std::error::Error for KeyManagerError {}

pub fn is_valid_private_key(value: &str) -> bool {
    let Some(hex) = value.strip_prefix("0x") else {
        return false;
    };

    hex.len() == 64 && hex.chars().all(|character| character.is_ascii_hexdigit())
}
