//! Failures travel separately from the action's successful output.
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::fmt;

const CALL_PREFIX: &str = "ACI_CALL_ERROR_V1:";
const PROVIDER_PREFIX: &str = "ACI_PROVIDER_ERROR_V1:";
const MAX_DETAIL_BYTES: usize = 4096;
pub const LEGACY_DETAIL_BYTES: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WriteOutcome {
    NotStarted,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CallError {
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<WriteOutcome>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub suberr: Option<Value>,
}

// Preserve the difference between an omitted detail and explicit JSON null.
fn present<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(d).map(Some)
}

impl CallError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            outcome: None,
            suberr: None,
        }
    }

    pub fn invalid_result() -> Self {
        Self::new(
            "InvalidResult",
            "The provider returned a result that does not match the action's output schema.",
        )
    }

    pub fn provider_failed(detail: Option<Value>) -> Self {
        let mut err = Self::new(
            "ProviderFailed",
            "The provider could not complete the action.",
        );
        err.suberr = detail;
        err
    }

    /// Best-effort compatibility for old providers. Never interpret arbitrary
    /// log text as structured fields or as an ACI error code.
    pub fn legacy_provider(stderr: &[u8]) -> Self {
        let truncated = stderr.len() > LEGACY_DETAIL_BYTES;
        let part = &stderr[..stderr.len().min(LEGACY_DETAIL_BYTES)];
        let text = match std::str::from_utf8(part) {
            Ok(s) => s,
            Err(e) if truncated && e.error_len().is_none() => {
                std::str::from_utf8(&part[..e.valid_up_to()]).unwrap_or_default()
            }
            Err(_) => return CallError::provider_failed(None),
        };
        let line = text.lines().next().unwrap_or_default().trim();
        let lower = line.to_ascii_lowercase();
        if line.is_empty()
            || line.chars().any(char::is_control)
            || [
                "token",
                "bearer ",
                "api_key",
                "api-key",
                "authorization",
                "password",
                "secret",
                "traceback",
                "panicked at",
            ]
            .iter()
            .any(|key| lower.contains(key))
        {
            return CallError::provider_failed(None);
        }
        let suffix = if truncated || text.trim_end().contains('\n') {
            " [truncated]"
        } else {
            ""
        };
        CallError::provider_failed(Some(Value::String(format!("{line}{suffix}"))))
    }

    pub fn for_write(mut self, started: bool) -> Self {
        self.outcome = Some(if started {
            self.message.push_str(" Verify the result before retrying.");
            WriteOutcome::Unknown
        } else {
            WriteOutcome::NotStarted
        });
        self
    }

    /// The marker distinguishes ACI errors from an older manager's plain D-Bus messages.
    pub fn to_wire(&self) -> String {
        format!("{CALL_PREFIX}{}", serde_json::json!(self))
    }

    pub fn from_wire(text: &str) -> Option<Self> {
        serde_json::from_str(text.strip_prefix(CALL_PREFIX)?).ok()
    }
}

impl fmt::Display for CallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)?;
        if let Some(detail) = &self.suberr {
            match detail {
                Value::String(s) => write!(f, " {s}")?,
                other => write!(f, " {other}")?,
            }
        }
        Ok(())
    }
}
impl std::error::Error for CallError {}

/// Only these categories may cross the provider boundary. The manager owns
/// authorization errors, write outcomes and the outer error message.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderFailure {
    Public(Value),
    Private,
    InvalidRequest,
    InvalidResult,
    Cancelled,
    HandlerFailed,
}

impl ProviderFailure {
    /// Apply the same public detail limit on every transport.
    pub fn bounded(self) -> Self {
        let body = serde_json::json!(self).to_string();
        if body.len() > MAX_DETAIL_BYTES {
            // Never pass a partial JSON document off as structured provider data.
            let mut preview = match self {
                Self::Public(Value::String(text)) => text,
                _ => body,
            };
            preview.truncate(preview.floor_char_boundary(MAX_DETAIL_BYTES / 2));
            preview.push_str(" [truncated]");
            let truncated = Self::Public(Value::String(preview));
            if serde_json::json!(truncated).to_string().len() > MAX_DETAIL_BYTES {
                return Self::Public(Value::String(
                    "Provider detail exceeded the size limit. [truncated]".into(),
                ));
            }
            return truncated;
        }
        self
    }

    pub fn to_wire(&self) -> String {
        format!(
            "{PROVIDER_PREFIX}{}",
            serde_json::json!(self.clone().bounded())
        )
    }

    pub fn from_wire(text: &str) -> Option<Self> {
        let body = text.strip_prefix(PROVIDER_PREFIX)?;
        if body.len() > MAX_DETAIL_BYTES {
            return Some(Self::Private);
        }
        Some(serde_json::from_str(body).unwrap_or(Self::Private))
    }

    pub fn into_call_error(self) -> CallError {
        match self {
            Self::Public(value) => CallError::provider_failed(Some(value)),
            Self::Private => CallError::provider_failed(None),
            Self::InvalidRequest => CallError::new(
                "InvalidRequest",
                "The provider rejected the request. Refresh the action and check the arguments.",
            ),
            Self::InvalidResult => CallError::invalid_result(),
            Self::Cancelled => CallError::new("Cancelled", "The provider cancelled the action."),
            Self::HandlerFailed => CallError::new(
                "HandlerFailed",
                "The provider stopped while processing the action.",
            ),
        }
    }
}
