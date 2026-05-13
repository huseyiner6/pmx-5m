use std::process::Command;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NtpSyncStatus {
    Synchronized,
    Unsynchronized,
    Unavailable,
}

impl NtpSyncStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Synchronized => "SYNCHRONIZED",
            Self::Unsynchronized => "UNSYNCHRONIZED",
            Self::Unavailable => "UNAVAILABLE",
        }
    }

    pub fn blocks_live_orders(&self) -> bool {
        !matches!(self, Self::Synchronized)
    }
}

pub struct NtpMonitor;

impl NtpMonitor {
    pub fn detect() -> NtpSyncStatus {
        if let Ok(value) = std::env::var("PMX5M_NTP_SYNC_STATUS") {
            return parse_ntp_status(&value);
        }

        match Command::new("timedatectl")
            .args(["show", "-p", "NTPSynchronized", "--value"])
            .output()
        {
            Ok(output) if output.status.success() => {
                parse_ntp_status(&String::from_utf8_lossy(&output.stdout))
            }
            _ => NtpSyncStatus::Unavailable,
        }
    }
}

pub fn parse_ntp_status(value: &str) -> NtpSyncStatus {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "yes" | "true" | "on" | "synchronized" => NtpSyncStatus::Synchronized,
        "0" | "no" | "false" | "off" | "unsynchronized" => NtpSyncStatus::Unsynchronized,
        _ => NtpSyncStatus::Unavailable,
    }
}
