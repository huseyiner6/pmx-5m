use crate::time::exchange_time::server_time_offset_ms;
use crate::time::ntp_monitor::NtpSyncStatus;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TimeCheckStatus {
    Green,
    Warn,
    Fail,
}

impl TimeCheckStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Green => "GREEN",
            Self::Warn => "WARN",
            Self::Fail => "FAIL",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TimeCheck {
    pub name: &'static str,
    pub status: TimeCheckStatus,
    pub reason: &'static str,
    pub observed_ms: Option<i64>,
    pub threshold_ms: Option<i64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TimeDoctorReport {
    pub verdict: TimeCheckStatus,
    pub checks: Vec<TimeCheck>,
}

impl TimeDoctorReport {
    pub fn status_text(&self) -> &'static str {
        self.verdict.as_str()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClockSkewThresholds {
    pub warn_server_offset_ms: i64,
    pub max_server_offset_ms: i64,
    pub max_http_date_offset_ms: i64,
}

pub fn evaluate_server_offset(
    os_time_ms: i64,
    server_time_ms: Option<i64>,
    thresholds: ClockSkewThresholds,
) -> TimeCheck {
    let Some(server_time_ms) = server_time_ms else {
        return TimeCheck {
            name: "server_time",
            status: TimeCheckStatus::Fail,
            reason: "SERVER_TIME_UNAVAILABLE",
            observed_ms: None,
            threshold_ms: Some(thresholds.max_server_offset_ms),
        };
    };

    let offset_ms = server_time_offset_ms(os_time_ms, server_time_ms);
    classify_offset(
        "server_time",
        offset_ms,
        thresholds.warn_server_offset_ms,
        thresholds.max_server_offset_ms,
    )
}

pub fn evaluate_http_date_offset(
    os_time_ms: i64,
    http_date_time_ms: Option<i64>,
    thresholds: ClockSkewThresholds,
) -> TimeCheck {
    let Some(http_date_time_ms) = http_date_time_ms else {
        return TimeCheck {
            name: "http_date",
            status: TimeCheckStatus::Warn,
            reason: "HTTP_DATE_UNAVAILABLE",
            observed_ms: None,
            threshold_ms: Some(thresholds.max_http_date_offset_ms),
        };
    };

    let offset_ms = http_date_time_ms - os_time_ms;
    classify_offset(
        "http_date",
        offset_ms,
        thresholds.warn_server_offset_ms,
        thresholds.max_http_date_offset_ms,
    )
}

pub fn evaluate_ntp(ntp_status: NtpSyncStatus) -> TimeCheck {
    match ntp_status {
        NtpSyncStatus::Synchronized => TimeCheck {
            name: "ntp",
            status: TimeCheckStatus::Green,
            reason: "NTP_SYNCHRONIZED",
            observed_ms: None,
            threshold_ms: None,
        },
        NtpSyncStatus::Unsynchronized => TimeCheck {
            name: "ntp",
            status: TimeCheckStatus::Fail,
            reason: "NTP_UNSYNCHRONIZED",
            observed_ms: None,
            threshold_ms: None,
        },
        NtpSyncStatus::Unavailable => TimeCheck {
            name: "ntp",
            status: TimeCheckStatus::Fail,
            reason: "NTP_STATUS_UNAVAILABLE",
            observed_ms: None,
            threshold_ms: None,
        },
    }
}

pub fn aggregate_time_report(checks: Vec<TimeCheck>) -> TimeDoctorReport {
    let verdict = if checks
        .iter()
        .any(|check| check.status == TimeCheckStatus::Fail)
    {
        TimeCheckStatus::Fail
    } else if checks
        .iter()
        .any(|check| check.status == TimeCheckStatus::Warn)
    {
        TimeCheckStatus::Warn
    } else {
        TimeCheckStatus::Green
    };

    TimeDoctorReport { verdict, checks }
}

fn classify_offset(name: &'static str, offset_ms: i64, warn_ms: i64, max_ms: i64) -> TimeCheck {
    let abs_offset = offset_ms.abs();
    if abs_offset > max_ms {
        TimeCheck {
            name,
            status: TimeCheckStatus::Fail,
            reason: "CLOCK_OFFSET_EXCEEDS_MAX",
            observed_ms: Some(offset_ms),
            threshold_ms: Some(max_ms),
        }
    } else if abs_offset > warn_ms {
        TimeCheck {
            name,
            status: TimeCheckStatus::Warn,
            reason: "CLOCK_OFFSET_WARN",
            observed_ms: Some(offset_ms),
            threshold_ms: Some(warn_ms),
        }
    } else {
        TimeCheck {
            name,
            status: TimeCheckStatus::Green,
            reason: "CLOCK_OFFSET_OK",
            observed_ms: Some(offset_ms),
            threshold_ms: Some(max_ms),
        }
    }
}
