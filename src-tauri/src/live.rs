//! Optional online "Live conversation": a provider-neutral session engine.
//!
//! Design: `docs/live-conversation.md`. This module owns the socket, the hard
//! cap and the idle timeout. It uses no Tauri types: events leave through a
//! plain closure, as in `download.rs`. Consent and the enabled preference are
//! checked by the command layer (package B) with [`check_start_gates`], before
//! any request is built.
//!
//! Isolation rules that hold here: nothing in this module opens a socket
//! unless the caller starts a session, a key is never logged, formatted or
//! serialized, and audio and transcripts are never logged or put in errors.

#![allow(
    dead_code,
    reason = "Live conversation package B (commands, key storage) consumes this module"
)]

use std::sync::atomic::AtomicBool;
use std::sync::Mutex;

use tokio::sync::mpsc;

/// Version of the consent text. `live_consented_version` must reach this
/// before a session may start. Bump it when the consent text changes.
pub const LIVE_CONSENT_VERSION: i64 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LiveProvider {
    Gemini,
    Openai,
}

impl LiveProvider {
    /// The wire/pref spelling, also the keychain account name.
    pub fn as_str(self) -> &'static str {
        match self {
            LiveProvider::Gemini => "gemini",
            LiveProvider::Openai => "openai",
        }
    }

    /// Microphone sample rate the provider expects (Hz).
    pub fn input_sample_rate(self) -> u32 {
        match self {
            LiveProvider::Gemini => 16_000,
            LiveProvider::Openai => 24_000,
        }
    }

    /// Rate of the audio the provider sends back (Hz); 24 kHz for both.
    pub fn output_sample_rate(self) -> u32 {
        24_000
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LiveScenario {
    Conversation,
    Interview,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LiveEvent {
    /// 24 kHz mono PCM16 little-endian, base64.
    Audio {
        pcm16_base64: String,
    },
    UserText {
        text: String,
        done: bool,
    },
    ModelText {
        text: String,
        done: bool,
    },
    Interrupted,
    TurnDone,
    Usage {
        input_tokens: Option<u64>,
        output_tokens: Option<u64>,
    },
    GoAway {
        time_left_secs: Option<u64>,
    },
    Warning {
        remaining_secs: u64,
    },
    Ended {
        reason: LiveEndReason,
    },
    Error {
        code: LiveErrorCode,
        message: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveEndReason {
    User,
    Cap,
    Idle,
    Provider,
    Error,
    Disabled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveErrorCode {
    NoNetwork,
    Auth,
    Forbidden,
    Quota,
    Timeout,
    Provider,
    Unknown,
}

/// Everything a session needs that is not the key.
pub struct LiveConfig {
    pub provider: LiveProvider,
    /// From preferences, never from the webview.
    pub model: String,
    pub scenario: LiveScenario,
    /// Already clamped by `prefs::sanitize`.
    pub max_minutes: u32,
}

/// An API key. Never Debug-printed, never serialized. The manual `Debug`
/// prints `ApiKey(***)`; the only way to read the text is [`ApiKey::expose`].
pub struct ApiKey(String);

impl ApiKey {
    pub fn new(key: String) -> Self {
        ApiKey(key)
    }

    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.trim().is_empty()
    }
}

impl std::fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ApiKey(***)")
    }
}

/// Messages from the command layer to a running session.
pub enum SessionIn {
    /// PCM16 little-endian bytes at the provider's input rate.
    Audio(Vec<u8>),
    Interrupt,
    Stop,
}

/// Handle to the one running session, kept in [`LiveState`].
pub struct ActiveSession {
    pub id: String,
    pub tx: mpsc::Sender<SessionIn>,
}

/// Managed state for live sessions. Package B adds the key store here.
#[derive(Default)]
pub struct LiveState {
    pub active: Mutex<Option<ActiveSession>>,
    /// Set while a start is in flight, so two starts cannot both pass the
    /// busy check before either registers its session.
    pub busy: AtomicBool,
}

/// An error that never carries key text, audio or a transcript.
#[derive(Debug, thiserror::Error)]
#[error("live session error ({code:?}): {message}")]
pub struct LiveError {
    pub code: LiveErrorCode,
    pub message: String,
}

impl LiveError {
    pub fn new(code: LiveErrorCode, message: impl Into<String>) -> Self {
        LiveError {
            code,
            message: message.into(),
        }
    }
}

/// Error prefixes the frontend matches (like `UPDATE_*`).
pub const ERR_DISABLED: &str = "LIVE_DISABLED:";
pub const ERR_CONSENT_REQUIRED: &str = "LIVE_CONSENT_REQUIRED:";
pub const ERR_BUSY: &str = "LIVE_BUSY:";
pub const ERR_NO_KEY: &str = "LIVE_NO_KEY:";
pub const ERR_NO_SESSION: &str = "LIVE_NO_SESSION:";
pub const ERR_PROVIDER: &str = "LIVE_PROVIDER:";

/// The refusals that happen before any request is built, in the guide's
/// order: disabled, consent, busy, no key. Pure, so the command layer and its
/// tests can assert that no socket opens on a refusal.
pub fn check_start_gates(
    enabled: bool,
    consented_version: i64,
    busy: bool,
    has_key: bool,
) -> Result<(), String> {
    if !enabled {
        return Err(format!("{ERR_DISABLED} live conversation is turned off"));
    }
    if consented_version < LIVE_CONSENT_VERSION {
        return Err(format!(
            "{ERR_CONSENT_REQUIRED} live conversation needs your consent first"
        ));
    }
    if busy {
        return Err(format!("{ERR_BUSY} a live session is already running"));
    }
    if !has_key {
        return Err(format!("{ERR_NO_KEY} no key saved for this provider"));
    }
    Ok(())
}
