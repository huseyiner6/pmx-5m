use crate::wallet::key_manager::{KeyManager, KeyManagerError};
use std::fmt;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SignerHealthStatus {
    Healthy,
    MissingKey,
    InvalidKey,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SignerHealthReport {
    pub status: SignerHealthStatus,
    pub reason: &'static str,
}

impl SignerHealthReport {
    pub fn from_key_manager_result(result: &Result<KeyManager, KeyManagerError>) -> Self {
        match result {
            Ok(_) => Self {
                status: SignerHealthStatus::Healthy,
                reason: "KEY_MANAGER_HEALTHY",
            },
            Err(KeyManagerError::MissingPrivateKey) => Self {
                status: SignerHealthStatus::MissingKey,
                reason: "MISSING_PRIVATE_KEY",
            },
            Err(KeyManagerError::InvalidPrivateKey { .. }) => Self {
                status: SignerHealthStatus::InvalidKey,
                reason: "INVALID_PRIVATE_KEY",
            },
        }
    }

    pub fn is_healthy(&self) -> bool {
        self.status == SignerHealthStatus::Healthy
    }
}

impl fmt::Display for SignerHealthReport {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.reason)
    }
}
