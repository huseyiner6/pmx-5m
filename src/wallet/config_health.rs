use crate::config::WalletConfig;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WalletConfigIssue {
    MissingSignatureType,
    MissingFunderAddress,
    /// Delegated signing requires signer_address != funder_address.
    SignerFunderAddressMismatch,
}

impl WalletConfigIssue {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::MissingSignatureType => "MISSING_SIGNATURE_TYPE",
            Self::MissingFunderAddress => "MISSING_FUNDER_ADDRESS",
            Self::SignerFunderAddressMismatch => "SIGNER_FUNDER_ADDRESS_MISMATCH",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WalletConfigHealth {
    pub issues: Vec<WalletConfigIssue>,
}

impl WalletConfigHealth {
    pub fn from_config(config: &WalletConfig) -> Self {
        let mut issues = Vec::new();

        if config.signature_type.is_empty() {
            issues.push(WalletConfigIssue::MissingSignatureType);
        }

        if config.funder_address.is_empty() {
            issues.push(WalletConfigIssue::MissingFunderAddress);
        }

        if !config.signer_address.is_empty()
            && !config.funder_address.is_empty()
            && config.signer_address == config.funder_address
        {
            issues.push(WalletConfigIssue::SignerFunderAddressMismatch);
        }

        Self { issues }
    }

    pub fn is_healthy(&self) -> bool {
        self.issues.is_empty()
    }

    pub fn first_issue_str(&self) -> Option<&'static str> {
        self.issues.first().map(|i| i.as_str())
    }
}
