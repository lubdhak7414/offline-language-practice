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

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use tokio::sync::{mpsc, watch};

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
    #[allow(
        dead_code,
        reason = "part of the guide's struct; the provider also travels as run_session's own argument"
    )]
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
    /// Set when the session is being stopped because live conversation was
    /// turned off, so its final `Ended` event says `disabled`, not `user`.
    pub disabled: Arc<AtomicBool>,
}

/// Managed state for live sessions: the one running session and the key store.
pub struct LiveState {
    pub active: Mutex<Option<ActiveSession>>,
    /// Set while a start is in flight, so two starts cannot both pass the
    /// busy check before either registers its session.
    pub busy: AtomicBool,
    /// Where API keys live. Reading nothing until a command asks.
    pub keys: Arc<dyn crate::live_keys::KeyStore>,
}

impl LiveState {
    pub fn new(keys: Arc<dyn crate::live_keys::KeyStore>) -> Self {
        LiveState {
            active: Mutex::new(None),
            busy: AtomicBool::new(false),
            keys,
        }
    }
}

impl Default for LiveState {
    /// The real store: the OS keychain, session-only when there is none.
    fn default() -> Self {
        LiveState::new(Arc::new(crate::live_keys::KeyringStore::new()))
    }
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

// ---------------------------------------------------------------------------
// Pure builders and parsers. No I/O. Wire formats are from provider
// documentation and are UNVERIFIED against a live key (guide section 5);
// the spike S1 confirms them. Everything is covered by fixture tests.
// ---------------------------------------------------------------------------

use base64::Engine as _;
use serde_json::{json, Value};

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;

pub fn gemini_endpoint() -> &'static str {
    "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent"
}

/// `model` comes from sanitized preferences (`^[A-Za-z0-9._-]{1,64}$`), so it
/// needs no escaping.
pub fn openai_endpoint(model: &str) -> String {
    format!("wss://api.openai.com/v1/realtime?model={model}")
}

/// Scenario wording is the owner's decision (guide section 5, item 11). These
/// are neutral placeholders that keep the replies short and spoken.
fn scenario_instructions(scenario: LiveScenario) -> &'static str {
    match scenario {
        LiveScenario::Conversation => {
            "You are a friendly English conversation partner. Keep replies short and natural, \
             and ask one follow-up question at a time."
        }
        LiveScenario::Interview => {
            "You are conducting a practice job interview in English. Ask one question at a \
             time, listen to the whole answer, then ask a relevant follow-up or the next question."
        }
    }
}

pub fn gemini_setup(cfg: &LiveConfig) -> Value {
    let model = if cfg.model.starts_with("models/") {
        cfg.model.clone()
    } else {
        format!("models/{}", cfg.model)
    };
    json!({
        "setup": {
            "model": model,
            "generationConfig": { "responseModalities": ["AUDIO"] },
            "systemInstruction": {
                "parts": [{ "text": scenario_instructions(cfg.scenario) }]
            },
            "inputAudioTranscription": {},
            "outputAudioTranscription": {}
        }
    })
}

/// Input is 16 kHz mono PCM16 little-endian.
pub fn gemini_audio_frame(pcm16_le: &[u8]) -> Value {
    json!({
        "realtimeInput": {
            "audio": { "data": B64.encode(pcm16_le), "mimeType": "audio/pcm;rate=16000" }
        }
    })
}

pub fn openai_session_update(cfg: &LiveConfig) -> Value {
    json!({
        "type": "session.update",
        "session": {
            "type": "realtime",
            "output_modalities": ["audio"],
            "instructions": scenario_instructions(cfg.scenario),
            "audio": {
                "input": {
                    "format": { "type": "audio/pcm", "rate": 24000 },
                    "transcription": { "model": "gpt-4o-mini-transcribe" },
                    "turn_detection": { "type": "server_vad" }
                },
                "output": {
                    "format": { "type": "audio/pcm", "rate": 24000 }
                }
            }
        }
    })
}

/// Input is 24 kHz mono PCM16 little-endian.
pub fn openai_audio_append(pcm16_le: &[u8]) -> Value {
    json!({ "type": "input_audio_buffer.append", "audio": B64.encode(pcm16_le) })
}

pub fn openai_cancel_response() -> Value {
    json!({ "type": "response.cancel" })
}

#[allow(
    dead_code,
    reason = "needs the played position from the webview; no command sends it yet"
)]
pub fn openai_truncate(item_id: &str, content_index: u32, audio_end_ms: u32) -> Value {
    json!({
        "type": "conversation.item.truncate",
        "item_id": item_id,
        "content_index": content_index,
        "audio_end_ms": audio_end_ms
    })
}

/// 401 Auth, 403 Forbidden, 429 Quota, anything else Provider.
pub fn map_http_status(status: u16) -> LiveErrorCode {
    match status {
        401 => LiveErrorCode::Auth,
        403 => LiveErrorCode::Forbidden,
        429 => LiveErrorCode::Quota,
        _ => LiveErrorCode::Provider,
    }
}

/// Fixed user-facing text per code. Provider text is never forwarded: it can
/// echo request content.
fn message_for(code: LiveErrorCode) -> &'static str {
    match code {
        LiveErrorCode::NoNetwork => "Could not reach the provider. Check your connection.",
        LiveErrorCode::Auth => "The provider rejected the key.",
        LiveErrorCode::Forbidden => "The key is not allowed to use live conversation.",
        LiveErrorCode::Quota => "The provider says the quota or rate limit is used up.",
        LiveErrorCode::Timeout => "The provider did not answer in time.",
        LiveErrorCode::Provider => "The provider reported an error.",
        LiveErrorCode::Unknown => "The live session failed.",
    }
}

fn error_event(code: LiveErrorCode) -> LiveEvent {
    LiveEvent::Error {
        code,
        message: message_for(code).to_string(),
    }
}

/// Strips any `key=` query value and any `Bearer` token. Over-redacts rather
/// than under-redacts (`monkey=x` is redacted too).
#[allow(
    dead_code,
    reason = "no error path carries a URL or header today; kept for the first one that does"
)]
pub fn redact(msg: &str) -> String {
    fn scrub(input: &str, needle: &str, stop: fn(char) -> bool) -> String {
        let lower = input.to_ascii_lowercase();
        let mut out = String::with_capacity(input.len());
        let mut at = 0;
        while let Some(rel) = lower[at..].find(needle) {
            let value_start = at + rel + needle.len();
            out.push_str(&input[at..value_start]);
            out.push_str("***");
            let rest = &input[value_start..];
            at = value_start + rest.find(stop).unwrap_or(rest.len());
        }
        out.push_str(&input[at..]);
        out
    }
    let stop_query: fn(char) -> bool =
        |c| c == '&' || c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | ')');
    let stop_token: fn(char) -> bool = |c| c.is_whitespace() || matches!(c, '"' | '\'' | ',');
    scrub(&scrub(msg, "key=", stop_query), "bearer ", stop_token)
}

fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// "30s", "1.5s" or a bare number of seconds.
fn parse_secs(v: &Value) -> Option<u64> {
    match v {
        Value::String(s) => s
            .trim()
            .trim_end_matches('s')
            .parse::<f64>()
            .ok()
            .filter(|f| f.is_finite() && *f >= 0.0)
            .map(|f| f as u64),
        Value::Number(n) => n.as_u64(),
        _ => None,
    }
}

fn gemini_error_code(err: &Value) -> LiveErrorCode {
    match err.get("status").and_then(Value::as_str) {
        Some("RESOURCE_EXHAUSTED") => return LiveErrorCode::Quota,
        Some("UNAUTHENTICATED") => return LiveErrorCode::Auth,
        Some("PERMISSION_DENIED") => return LiveErrorCode::Forbidden,
        _ => {}
    }
    err.get("code")
        .and_then(Value::as_u64)
        .and_then(|c| u16::try_from(c).ok())
        .map(map_http_status)
        .unwrap_or(LiveErrorCode::Provider)
}

/// True for Gemini's `setupComplete` message.
pub fn gemini_is_setup_complete(text: &str) -> bool {
    serde_json::from_str::<Value>(text)
        .map(|v| v.get("setupComplete").is_some())
        .unwrap_or(false)
}

/// True for OpenAI's acknowledgement of `session.update`.
pub fn openai_is_session_updated(text: &str) -> bool {
    serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|v| {
            v.get("type")
                .and_then(Value::as_str)
                .map(|t| t == "session.updated")
        })
        .unwrap_or(false)
}

/// One Gemini server message to zero or more neutral events, in a fixed order:
/// audio, user text, model text, interrupted, turn done, usage, go-away.
/// Gemini sends transcript chunks without a "final" marker, so text chunks are
/// `done: false` and `TurnDone` closes the turn. Unparseable or unknown
/// messages yield nothing.
pub fn parse_gemini(text: &str) -> Vec<LiveEvent> {
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Some(err) = v.get("error") {
        out.push(error_event(gemini_error_code(err)));
        return out;
    }
    if let Some(sc) = v.get("serverContent") {
        if let Some(parts) = sc
            .get("modelTurn")
            .and_then(|m| m.get("parts"))
            .and_then(Value::as_array)
        {
            for part in parts {
                if let Some(data) = part
                    .get("inlineData")
                    .and_then(|d| d.get("data"))
                    .and_then(Value::as_str)
                {
                    out.push(LiveEvent::Audio {
                        pcm16_base64: data.to_string(),
                    });
                }
            }
        }
        if let Some(t) = sc
            .get("inputTranscription")
            .and_then(|t| t.get("text"))
            .and_then(Value::as_str)
        {
            out.push(LiveEvent::UserText {
                text: t.to_string(),
                done: false,
            });
        }
        if let Some(t) = sc
            .get("outputTranscription")
            .and_then(|t| t.get("text"))
            .and_then(Value::as_str)
        {
            out.push(LiveEvent::ModelText {
                text: t.to_string(),
                done: false,
            });
        }
        if sc.get("interrupted").and_then(Value::as_bool) == Some(true) {
            out.push(LiveEvent::Interrupted);
        }
        if sc.get("turnComplete").and_then(Value::as_bool) == Some(true) {
            out.push(LiveEvent::TurnDone);
        }
    }
    if let Some(u) = v.get("usageMetadata") {
        let input = u.get("promptTokenCount").and_then(Value::as_u64);
        let output = u
            .get("responseTokenCount")
            .or_else(|| u.get("candidatesTokenCount"))
            .and_then(Value::as_u64);
        if input.is_some() || output.is_some() {
            out.push(LiveEvent::Usage {
                input_tokens: input,
                output_tokens: output,
            });
        }
    }
    if let Some(g) = v.get("goAway") {
        out.push(LiveEvent::GoAway {
            time_left_secs: g.get("timeLeft").and_then(parse_secs),
        });
    }
    out
}

fn openai_error_code(err: &Value) -> LiveErrorCode {
    let code = err.get("code").and_then(Value::as_str).unwrap_or("");
    let ty = err.get("type").and_then(Value::as_str).unwrap_or("");
    match code {
        "invalid_api_key" => LiveErrorCode::Auth,
        "insufficient_quota" | "rate_limit_exceeded" => LiveErrorCode::Quota,
        "model_not_found" | "permission_denied" => LiveErrorCode::Forbidden,
        _ if ty == "insufficient_quota" || ty == "rate_limit_error" => LiveErrorCode::Quota,
        _ if ty == "authentication_error" => LiveErrorCode::Auth,
        _ => LiveErrorCode::Provider,
    }
}

/// One OpenAI Realtime server event to neutral events. Accepts both the GA
/// (`response.output_audio.*`) and the earlier (`response.audio.*`) names,
/// because the spike has not yet confirmed which the server sends.
/// Unknown events yield nothing.
pub fn parse_openai(text: &str) -> Vec<LiveEvent> {
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let delta = || v.get("delta").and_then(Value::as_str).map(str::to_string);
    let transcript = || {
        v.get("transcript")
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    let one = |e: Option<LiveEvent>| e.into_iter().collect::<Vec<_>>();
    match v.get("type").and_then(Value::as_str).unwrap_or("") {
        "response.output_audio.delta" | "response.audio.delta" => {
            one(delta().map(|d| LiveEvent::Audio { pcm16_base64: d }))
        }
        "response.output_audio_transcript.delta" | "response.audio_transcript.delta" => {
            one(delta().map(|t| LiveEvent::ModelText {
                text: t,
                done: false,
            }))
        }
        "response.output_audio_transcript.done" | "response.audio_transcript.done" => {
            one(transcript().map(|t| LiveEvent::ModelText {
                text: t,
                done: true,
            }))
        }
        "conversation.item.input_audio_transcription.delta" => {
            one(delta().map(|t| LiveEvent::UserText {
                text: t,
                done: false,
            }))
        }
        "conversation.item.input_audio_transcription.completed" => {
            one(transcript().map(|t| LiveEvent::UserText {
                text: t,
                done: true,
            }))
        }
        // The learner started speaking over the reply: drop queued playback.
        "input_audio_buffer.speech_started" => vec![LiveEvent::Interrupted],
        "response.done" => {
            let mut out = vec![LiveEvent::TurnDone];
            if let Some(u) = v.get("response").and_then(|r| r.get("usage")) {
                let input = u.get("input_tokens").and_then(Value::as_u64);
                let output = u.get("output_tokens").and_then(Value::as_u64);
                if input.is_some() || output.is_some() {
                    out.push(LiveEvent::Usage {
                        input_tokens: input,
                        output_tokens: output,
                    });
                }
            }
            out
        }
        // Interrupt pressed when the reply had already finished generating (it
        // can still be playing): there is nothing to cancel, so carry on.
        "error"
            if v.pointer("/error/code").and_then(Value::as_str)
                == Some("response_cancel_not_active") =>
        {
            Vec::new()
        }
        "error" => vec![error_event(
            v.get("error")
                .map(openai_error_code)
                .unwrap_or(LiveErrorCode::Provider),
        )],
        _ => Vec::new(),
    }
}

fn parse_for(provider: LiveProvider, text: &str) -> Vec<LiveEvent> {
    match provider {
        LiveProvider::Gemini => parse_gemini(text),
        LiveProvider::Openai => parse_openai(text),
    }
}

// ---------------------------------------------------------------------------
// Session task.
// ---------------------------------------------------------------------------

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::sync::oneshot;
use tokio::time::{sleep_until, timeout, Instant};
use tokio_tungstenite::tungstenite::{
    self,
    http::{header::AUTHORIZATION, HeaderValue},
    protocol::frame::coding::CloseCode,
    protocol::CloseFrame,
    Message,
};

type Ready = Option<oneshot::Sender<Result<(), LiveError>>>;

/// The endpoint is a field, never read from the environment: no override
/// exists in release builds (compare `updates::endpoint_override`).
pub struct SessionOptions {
    pub endpoint: String,
    pub connect_timeout: Duration,
    pub setup_timeout: Duration,
    pub idle: Duration,
}

impl SessionOptions {
    /// Real-provider defaults: 15 s connect, 15 s setup, 120 s idle.
    pub fn for_endpoint(endpoint: String) -> Self {
        SessionOptions {
            endpoint,
            connect_timeout: Duration::from_secs(15),
            setup_timeout: Duration::from_secs(15),
            idle: Duration::from_secs(120),
        }
    }
}

/// Run one session to its end. Emits a final `Ended` event itself, exactly
/// once, and returns the same reason. A failure emits `Error` first.
#[allow(
    dead_code,
    reason = "the commands use run_session_notify, which reports start-up; this is its fire-and-forget form"
)]
pub async fn run_session(
    provider: LiveProvider,
    key: ApiKey,
    cfg: LiveConfig,
    opts: SessionOptions,
    rx: mpsc::Receiver<SessionIn>,
    emit: &(dyn Fn(LiveEvent) + Send + Sync),
) -> LiveEndReason {
    run_session_notify(provider, key, cfg, opts, rx, emit, None).await
}

/// Like [`run_session`], and reports the outcome of connect and setup through
/// `ready` as soon as it is known, so a start command can return only after
/// the provider accepted the setup (Ok) or refuse with the error (Err).
pub async fn run_session_notify(
    provider: LiveProvider,
    key: ApiKey,
    cfg: LiveConfig,
    opts: SessionOptions,
    rx: mpsc::Receiver<SessionIn>,
    emit: &(dyn Fn(LiveEvent) + Send + Sync),
    ready: Ready,
) -> LiveEndReason {
    let cap = Duration::from_secs(u64::from(cfg.max_minutes) * 60);
    let limits = Limits {
        cap,
        warn_before: Duration::from_secs(60),
    };
    run_with_cap(provider, key, cfg, opts, rx, emit, ready, limits).await
}

/// Cap and warning lead time. Separate from `LiveConfig` so tests can use
/// milliseconds (prefs clamp `max_minutes` to at least 1).
struct Limits {
    cap: Duration,
    warn_before: Duration,
}

fn map_ws_error(e: &tungstenite::Error) -> LiveErrorCode {
    match e {
        tungstenite::Error::Http(resp) => map_http_status(resp.status().as_u16()),
        tungstenite::Error::Io(_) | tungstenite::Error::Tls(_) | tungstenite::Error::Url(_) => {
            LiveErrorCode::NoNetwork
        }
        _ => LiveErrorCode::Unknown,
    }
}

/// A provider close frame. A normal close is the provider ending the session
/// (no error); anything else is an error, classified without echoing the
/// provider's reason text.
fn classify_close(frame: Option<&CloseFrame>) -> Option<LiveErrorCode> {
    let frame = frame?;
    if matches!(frame.code, CloseCode::Normal | CloseCode::Away) {
        return None;
    }
    let reason = frame.reason.as_str().to_ascii_lowercase();
    if reason.contains("resource exhausted")
        || reason.contains("resource_exhausted")
        || reason.contains("quota")
    {
        return Some(LiveErrorCode::Quota);
    }
    if reason.contains("api key") || reason.contains("unauthenticated") {
        return Some(LiveErrorCode::Auth);
    }
    if reason.contains("permission") {
        return Some(LiveErrorCode::Forbidden);
    }
    Some(LiveErrorCode::Provider)
}

fn build_request(
    provider: LiveProvider,
    key: &ApiKey,
    endpoint: &str,
) -> Result<tungstenite::handshake::client::Request, LiveError> {
    use tungstenite::client::IntoClientRequest;
    let bad = || LiveError::new(LiveErrorCode::Unknown, message_for(LiveErrorCode::Unknown));
    match provider {
        LiveProvider::Gemini => {
            // The `key` query parameter is the documented transport for this
            // endpoint; a header is UNVERIFIED. Errors never carry the URL.
            let sep = if endpoint.contains('?') { '&' } else { '?' };
            let url = format!("{endpoint}{sep}key={}", percent_encode(key.expose()));
            url.into_client_request().map_err(|_| bad())
        }
        LiveProvider::Openai => {
            let mut req = endpoint.into_client_request().map_err(|_| bad())?;
            let mut value =
                HeaderValue::from_str(&format!("Bearer {}", key.expose())).map_err(|_| {
                    LiveError::new(LiveErrorCode::Auth, message_for(LiveErrorCode::Auth))
                })?;
            value.set_sensitive(true);
            req.headers_mut().insert(AUTHORIZATION, value);
            Ok(req)
        }
    }
}

/// Peak amplitude (of 32767, about -36 dBFS) above which a microphone frame
/// counts as sound. The webview streams every frame, silence included, so the
/// arrival of a frame says nothing about whether anyone is there.
const VOICE_PEAK: u16 = 500;

fn is_audible(pcm16_le: &[u8]) -> bool {
    let (samples, _) = pcm16_le.as_chunks::<2>();
    samples
        .iter()
        .any(|s| i16::from_le_bytes(*s).unsigned_abs() >= VOICE_PEAK)
}

/// Playing time of model audio (24 kHz mono PCM16, base64).
fn audio_duration(pcm16_base64: &str) -> Duration {
    Duration::from_millis(pcm16_base64.len() as u64 * 3 / 4 / 48)
}

/// The session loop cannot see the cap or a Stop while a send is pending, so
/// a socket that stops taking data is given up on.
const SEND_TIMEOUT: Duration = Duration::from_secs(10);

async fn send_json<S>(sink: &mut S, v: &Value) -> bool
where
    S: futures_util::Sink<Message> + Unpin,
{
    send_within(sink, v, SEND_TIMEOUT).await
}

async fn send_within<S>(sink: &mut S, v: &Value, limit: Duration) -> bool
where
    S: futures_util::Sink<Message> + Unpin,
{
    matches!(
        timeout(limit, sink.send(Message::text(v.to_string()))).await,
        Ok(Ok(()))
    )
}

fn frame_text(m: &Message) -> Option<String> {
    match m {
        Message::Text(t) => Some(t.as_str().to_string()),
        // Gemini sends its JSON in binary frames.
        Message::Binary(b) => std::str::from_utf8(b).ok().map(str::to_string),
        _ => None,
    }
}

/// Report a failure before the session is up, then end.
fn fail_start(
    emit: &(dyn Fn(LiveEvent) + Send + Sync),
    ready: &mut Ready,
    code: LiveErrorCode,
) -> LiveEndReason {
    emit(error_event(code));
    emit(LiveEvent::Ended {
        reason: LiveEndReason::Error,
    });
    if let Some(tx) = ready.take() {
        let _ = tx.send(Err(LiveError::new(code, message_for(code))));
    }
    LiveEndReason::Error
}

/// Commands the session loop has yet to take, and room kept beyond them so
/// that audio can never crowd out an Interrupt.
const PENDING_COMMANDS: usize = 64;
const CONTROL_ROOM: usize = 8;

/// Move commands into a queue of the session's own, raising Stop on a separate
/// signal. Stop is then seen at once, even while a send to a stalled socket is
/// pending and audio is queued ahead of it.
fn forward_commands(
    mut rx: mpsc::Receiver<SessionIn>,
) -> (mpsc::Receiver<SessionIn>, watch::Receiver<bool>) {
    let (tx, queued) = mpsc::channel(PENDING_COMMANDS + CONTROL_ROOM);
    let (stop_tx, stop_rx) = watch::channel(false);
    tokio::spawn(async move {
        loop {
            let msg = tokio::select! {
                _ = tx.closed() => break,
                msg = rx.recv() => msg,
            };
            match msg {
                None => break,
                Some(SessionIn::Stop) => {
                    let _ = stop_tx.send(true);
                    break;
                }
                // Audio that finds the queue full is dropped.
                Some(SessionIn::Audio(_)) if tx.capacity() <= CONTROL_ROOM => {}
                Some(other) => {
                    let _ = tx.try_send(other);
                }
            }
        }
    });
    (queued, stop_rx)
}

/// Resolves once Stop was asked for; never if it cannot be any more.
async fn stopped(stop: &mut watch::Receiver<bool>) {
    if stop.wait_for(|s| *s).await.is_err() {
        std::future::pending::<()>().await;
    }
}

/// The next command, a Stop first of all.
async fn next_command(
    rx: &mut mpsc::Receiver<SessionIn>,
    stop: &mut watch::Receiver<bool>,
) -> Option<SessionIn> {
    tokio::select! {
        biased;
        () = stopped(stop) => Some(SessionIn::Stop),
        cmd = rx.recv() => cmd,
    }
}

#[allow(clippy::too_many_arguments, reason = "seam shared with the tests")]
async fn run_with_cap(
    provider: LiveProvider,
    key: ApiKey,
    cfg: LiveConfig,
    opts: SessionOptions,
    rx: mpsc::Receiver<SessionIn>,
    emit: &(dyn Fn(LiveEvent) + Send + Sync),
    mut ready: Ready,
    limits: Limits,
) -> LiveEndReason {
    let (mut rx, mut stop) = forward_commands(rx);
    let request = match build_request(provider, &key, &opts.endpoint) {
        Ok(r) => r,
        Err(e) => return fail_start(emit, &mut ready, e.code),
    };
    drop(key);

    let ws = match timeout(
        opts.connect_timeout,
        tokio_tungstenite::connect_async(request),
    )
    .await
    {
        Err(_) => return fail_start(emit, &mut ready, LiveErrorCode::Timeout),
        Ok(Err(e)) => return fail_start(emit, &mut ready, map_ws_error(&e)),
        Ok(Ok((ws, _response))) => ws,
    };
    let (mut sink, mut stream) = ws.split();

    // Setup. Gemini: `setup` then `setupComplete`. OpenAI: `session.update`
    // then `session.updated`.
    let setup = match provider {
        LiveProvider::Gemini => gemini_setup(&cfg),
        LiveProvider::Openai => openai_session_update(&cfg),
    };
    if !send_json(&mut sink, &setup).await {
        return fail_start(emit, &mut ready, LiveErrorCode::NoNetwork);
    }
    let setup_deadline = Instant::now() + opts.setup_timeout;
    loop {
        tokio::select! {
            _ = sleep_until(setup_deadline) => {
                return fail_start(emit, &mut ready, LiveErrorCode::Timeout);
            }
            cmd = next_command(&mut rx, &mut stop) => match cmd {
                Some(SessionIn::Stop) | None => {
                    let _ = timeout(Duration::from_secs(2), sink.close()).await;
                    emit(LiveEvent::Ended { reason: LiveEndReason::User });
                    if let Some(tx) = ready.take() {
                        let _ = tx.send(Err(LiveError::new(
                            LiveErrorCode::Unknown,
                            "stopped before setup finished",
                        )));
                    }
                    return LiveEndReason::User;
                }
                Some(_) => {}
            },
            msg = stream.next() => match msg {
                None | Some(Err(_)) => {
                    return fail_start(emit, &mut ready, LiveErrorCode::NoNetwork);
                }
                Some(Ok(Message::Close(frame))) => {
                    let code = classify_close(frame.as_ref()).unwrap_or(LiveErrorCode::Provider);
                    return fail_start(emit, &mut ready, code);
                }
                Some(Ok(m)) => {
                    let Some(text) = frame_text(&m) else { continue };
                    let acked = match provider {
                        LiveProvider::Gemini => gemini_is_setup_complete(&text),
                        LiveProvider::Openai => openai_is_session_updated(&text),
                    };
                    if acked {
                        break;
                    }
                    let failed = parse_for(provider, &text).into_iter().find_map(|e| match e {
                        LiveEvent::Error { code, .. } => Some(code),
                        _ => None,
                    });
                    if let Some(code) = failed {
                        return fail_start(emit, &mut ready, code);
                    }
                }
            },
        }
    }
    if let Some(tx) = ready.take() {
        let _ = tx.send(Ok(()));
    }

    // Running. The cap is measured from the end of setup.
    let started = Instant::now();
    let cap_at = started + limits.cap;
    let warn_at = limits
        .cap
        .checked_sub(limits.warn_before)
        .filter(|d| !d.is_zero())
        .map(|d| started + d);
    let mut warned = false;
    let mut idle_at = started + opts.idle;
    // Replies arrive faster than they play, so the user may still be listening
    // long after the last audio event: idle time counts from the end of playback.
    let mut plays_until = started;

    let reason = loop {
        tokio::select! {
            _ = sleep_until(cap_at) => break LiveEndReason::Cap,
            _ = sleep_until(idle_at) => break LiveEndReason::Idle,
            _ = sleep_until(warn_at.unwrap_or(cap_at)), if !warned && warn_at.is_some() => {
                warned = true;
                emit(LiveEvent::Warning { remaining_secs: limits.warn_before.as_secs() });
            }
            cmd = next_command(&mut rx, &mut stop) => match cmd {
                None | Some(SessionIn::Stop) => break LiveEndReason::User,
                Some(SessionIn::Audio(bytes)) => {
                    if is_audible(&bytes) {
                        idle_at = idle_at.max(Instant::now() + opts.idle);
                    }
                    let frame = match provider {
                        LiveProvider::Gemini => gemini_audio_frame(&bytes),
                        LiveProvider::Openai => openai_audio_append(&bytes),
                    };
                    let sent = tokio::select! {
                        biased;
                        () = stopped(&mut stop) => break LiveEndReason::User,
                        sent = send_json(&mut sink, &frame) => sent,
                    };
                    if !sent {
                        emit(error_event(LiveErrorCode::NoNetwork));
                        break LiveEndReason::Error;
                    }
                }
                Some(SessionIn::Interrupt) => {
                    // Gemini detects barge-in itself. For OpenAI, cancel the
                    // response; truncating needs the played position, which
                    // only the webview knows (`openai_truncate` is for that).
                    if provider == LiveProvider::Openai {
                        let cancel = openai_cancel_response();
                        let sent = tokio::select! {
                            biased;
                            () = stopped(&mut stop) => break LiveEndReason::User,
                            sent = send_json(&mut sink, &cancel) => sent,
                        };
                        if !sent {
                            emit(error_event(LiveErrorCode::NoNetwork));
                            break LiveEndReason::Error;
                        }
                    }
                    // The webview drops the rest of the reply.
                    plays_until = Instant::now();
                    idle_at = plays_until + opts.idle;
                }
            },
            msg = stream.next() => match msg {
                None | Some(Err(_)) => {
                    emit(error_event(LiveErrorCode::NoNetwork));
                    break LiveEndReason::Error;
                }
                Some(Ok(Message::Close(frame))) => match classify_close(frame.as_ref()) {
                    Some(code) => {
                        emit(error_event(code));
                        break LiveEndReason::Error;
                    }
                    None => break LiveEndReason::Provider,
                },
                Some(Ok(m)) => {
                    let Some(text) = frame_text(&m) else { continue };
                    let mut end = None;
                    for ev in parse_for(provider, &text) {
                        match &ev {
                            LiveEvent::Audio { pcm16_base64 } => {
                                plays_until =
                                    plays_until.max(Instant::now()) + audio_duration(pcm16_base64);
                                idle_at = plays_until + opts.idle;
                            }
                            // Speech the provider heard or spoke, however quiet.
                            LiveEvent::UserText { .. } | LiveEvent::ModelText { .. } => {
                                idle_at = idle_at.max(Instant::now() + opts.idle);
                            }
                            // The webview drops what it had left to play.
                            LiveEvent::Interrupted => {
                                plays_until = Instant::now();
                                idle_at = plays_until + opts.idle;
                            }
                            LiveEvent::GoAway { .. } => end = Some(LiveEndReason::Provider),
                            LiveEvent::Error { .. } => end = Some(LiveEndReason::Error),
                            _ => {}
                        }
                        emit(ev);
                    }
                    if let Some(r) = end {
                        break r;
                    }
                }
            },
        }
    };

    let _ = timeout(Duration::from_secs(2), sink.close()).await;
    emit(LiveEvent::Ended { reason });
    reason
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::Future;
    use std::net::SocketAddr;
    use tokio::net::{TcpListener, TcpStream};
    use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
    use tokio_tungstenite::{accept_hdr_async, WebSocketStream};

    // Fake credentials only. Nothing here touches the network beyond 127.0.0.1.
    const FAKE_KEY: &str = "fake-key-ABC123";

    fn cfg(provider: LiveProvider) -> LiveConfig {
        LiveConfig {
            provider,
            model: "test-model".into(),
            scenario: LiveScenario::Conversation,
            max_minutes: 10,
        }
    }

    // ---- pure builders ----------------------------------------------------

    #[test]
    fn endpoints_are_fixed() {
        assert_eq!(
            gemini_endpoint(),
            "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent"
        );
        assert_eq!(
            openai_endpoint("gpt-x"),
            "wss://api.openai.com/v1/realtime?model=gpt-x"
        );
    }

    #[test]
    fn gemini_setup_exact() {
        let want = json!({
            "setup": {
                "model": "models/test-model",
                "generationConfig": { "responseModalities": ["AUDIO"] },
                "systemInstruction": { "parts": [{ "text": scenario_instructions(LiveScenario::Conversation) }] },
                "inputAudioTranscription": {},
                "outputAudioTranscription": {}
            }
        });
        assert_eq!(gemini_setup(&cfg(LiveProvider::Gemini)), want);
        // An already-prefixed id is not prefixed twice.
        let mut c = cfg(LiveProvider::Gemini);
        c.model = "models/abc".into();
        assert_eq!(gemini_setup(&c)["setup"]["model"], "models/abc");
        // The scenario changes the instruction.
        c.scenario = LiveScenario::Interview;
        assert_ne!(
            gemini_setup(&c)["setup"]["systemInstruction"],
            want["setup"]["systemInstruction"]
        );
    }

    #[test]
    fn gemini_audio_frame_exact() {
        assert_eq!(
            gemini_audio_frame(&[0, 1, 2, 3]),
            json!({"realtimeInput": {"audio": {"data": "AAECAw==", "mimeType": "audio/pcm;rate=16000"}}})
        );
    }

    #[test]
    fn openai_builders_exact() {
        assert_eq!(
            openai_session_update(&cfg(LiveProvider::Openai)),
            json!({
                "type": "session.update",
                "session": {
                    "type": "realtime",
                    "output_modalities": ["audio"],
                    "instructions": scenario_instructions(LiveScenario::Conversation),
                    "audio": {
                        "input": {
                            "format": {"type": "audio/pcm", "rate": 24000},
                            "transcription": {"model": "gpt-4o-mini-transcribe"},
                            "turn_detection": {"type": "server_vad"}
                        },
                        "output": {"format": {"type": "audio/pcm", "rate": 24000}}
                    }
                }
            })
        );
        assert_eq!(
            openai_audio_append(&[0, 1, 2, 3]),
            json!({"type": "input_audio_buffer.append", "audio": "AAECAw=="})
        );
        assert_eq!(openai_cancel_response(), json!({"type": "response.cancel"}));
        assert_eq!(
            openai_truncate("item_1", 0, 1500),
            json!({"type": "conversation.item.truncate", "item_id": "item_1", "content_index": 0, "audio_end_ms": 1500})
        );
    }

    #[test]
    fn http_status_mapping() {
        assert_eq!(map_http_status(401), LiveErrorCode::Auth);
        assert_eq!(map_http_status(403), LiveErrorCode::Forbidden);
        assert_eq!(map_http_status(429), LiveErrorCode::Quota);
        assert_eq!(map_http_status(500), LiveErrorCode::Provider);
        assert_eq!(map_http_status(400), LiveErrorCode::Provider);
    }

    #[test]
    fn api_key_debug_hides_the_key() {
        let k = ApiKey::new(FAKE_KEY.into());
        let shown = format!("{k:?}");
        assert_eq!(shown, "ApiKey(***)");
        assert!(!shown.contains(FAKE_KEY));
        assert!(!format!("{:#?}", Some(&k)).contains(FAKE_KEY));
    }

    #[test]
    fn redact_strips_key_and_bearer() {
        let r = redact("GET wss://h/x?alt=1&key=SECRET123&b=2 failed");
        assert_eq!(r, "GET wss://h/x?alt=1&key=***&b=2 failed");
        assert_eq!(redact("url (key=SECRET)"), "url (key=***)");
        assert_eq!(
            redact("Authorization: Bearer sk-abc123 rejected"),
            "Authorization: Bearer *** rejected"
        );
        assert_eq!(redact("header bearer TOKEN"), "header bearer ***");
        assert_eq!(redact("nothing to hide"), "nothing to hide");
        assert!(!redact("a?key=SECRET&key=SECOND").contains("SECRET"));
        assert!(!redact("a?key=SECRET&key=SECOND").contains("SECOND"));
        // Multi-byte text around a match does not panic or shift.
        assert_eq!(redact("héllo key=Ünï ok"), "héllo key=*** ok");
    }

    #[test]
    fn percent_encode_keeps_unreserved_only() {
        assert_eq!(percent_encode("aZ09-_.~"), "aZ09-_.~");
        assert_eq!(percent_encode("a b&c=d"), "a%20b%26c%3Dd");
    }

    #[test]
    fn gates_refuse_in_the_documented_order() {
        let ok = check_start_gates(true, LIVE_CONSENT_VERSION, false, true);
        assert!(ok.is_ok());
        // Everything wrong: the first refusal wins, in the guide's order.
        let e = check_start_gates(false, 0, true, false).unwrap_err();
        assert!(e.starts_with(ERR_DISABLED), "{e}");
        let e = check_start_gates(true, 0, true, false).unwrap_err();
        assert!(e.starts_with(ERR_CONSENT_REQUIRED), "{e}");
        let e = check_start_gates(true, LIVE_CONSENT_VERSION, true, false).unwrap_err();
        assert!(e.starts_with(ERR_BUSY), "{e}");
        let e = check_start_gates(true, LIVE_CONSENT_VERSION, false, false).unwrap_err();
        assert!(e.starts_with(ERR_NO_KEY), "{e}");
        // A newer consent version than required is fine.
        assert!(check_start_gates(true, LIVE_CONSENT_VERSION + 5, false, true).is_ok());
    }

    #[test]
    fn provider_rates_and_names() {
        assert_eq!(LiveProvider::Gemini.input_sample_rate(), 16_000);
        assert_eq!(LiveProvider::Openai.input_sample_rate(), 24_000);
        assert_eq!(LiveProvider::Gemini.output_sample_rate(), 24_000);
        assert_eq!(LiveProvider::Openai.as_str(), "openai");
        assert_eq!(
            serde_json::to_value(LiveProvider::Gemini).unwrap(),
            json!("gemini")
        );
        assert_eq!(
            serde_json::from_value::<LiveScenario>(json!("interview")).unwrap(),
            LiveScenario::Interview
        );
    }

    // ---- parsers ----------------------------------------------------------

    #[test]
    fn gemini_setup_ack_detection() {
        assert!(gemini_is_setup_complete(r#"{"setupComplete":{}}"#));
        assert!(!gemini_is_setup_complete(r#"{"serverContent":{}}"#));
        assert!(!gemini_is_setup_complete("not json"));
    }

    #[test]
    fn parse_gemini_full_message() {
        let text = r#"{"serverContent":{
            "modelTurn":{"parts":[{"inlineData":{"mimeType":"audio/pcm;rate=24000","data":"AAEC"}},{"text":"ignored"},{"inlineData":{"mimeType":"audio/pcm;rate=24000","data":"AwQF"}}]},
            "inputTranscription":{"text":"hello"},
            "outputTranscription":{"text":"hi there"},
            "interrupted":true,
            "turnComplete":true}}"#;
        assert_eq!(
            parse_gemini(text),
            vec![
                LiveEvent::Audio {
                    pcm16_base64: "AAEC".into()
                },
                LiveEvent::Audio {
                    pcm16_base64: "AwQF".into()
                },
                LiveEvent::UserText {
                    text: "hello".into(),
                    done: false
                },
                LiveEvent::ModelText {
                    text: "hi there".into(),
                    done: false
                },
                LiveEvent::Interrupted,
                LiveEvent::TurnDone,
            ]
        );
    }

    #[test]
    fn parse_gemini_usage_goaway_error_and_noise() {
        assert_eq!(
            parse_gemini(r#"{"usageMetadata":{"promptTokenCount":12,"responseTokenCount":34}}"#),
            vec![LiveEvent::Usage {
                input_tokens: Some(12),
                output_tokens: Some(34)
            }]
        );
        assert_eq!(
            parse_gemini(r#"{"usageMetadata":{"promptTokenCount":5,"candidatesTokenCount":6}}"#),
            vec![LiveEvent::Usage {
                input_tokens: Some(5),
                output_tokens: Some(6)
            }]
        );
        assert_eq!(
            parse_gemini(r#"{"usageMetadata":{"totalTokenCount":5}}"#),
            vec![]
        );
        assert_eq!(
            parse_gemini(r#"{"goAway":{"timeLeft":"30s"}}"#),
            vec![LiveEvent::GoAway {
                time_left_secs: Some(30)
            }]
        );
        assert_eq!(
            parse_gemini(r#"{"goAway":{}}"#),
            vec![LiveEvent::GoAway {
                time_left_secs: None
            }]
        );
        assert_eq!(
            parse_gemini(r#"{"error":{"code":429,"message":"x","status":"RESOURCE_EXHAUSTED"}}"#),
            vec![LiveEvent::Error {
                code: LiveErrorCode::Quota,
                message: message_for(LiveErrorCode::Quota).into()
            }]
        );
        assert_eq!(
            parse_gemini(r#"{"error":{"code":403}}"#),
            vec![error_event(LiveErrorCode::Forbidden)]
        );
        assert_eq!(
            parse_gemini(r#"{"error":{"code":400}}"#),
            vec![error_event(LiveErrorCode::Provider)]
        );
        // Neither noise nor unknown messages produce events.
        assert_eq!(parse_gemini("garbage"), vec![]);
        assert_eq!(parse_gemini(r#"{"setupComplete":{}}"#), vec![]);
        assert_eq!(
            parse_gemini(r#"{"serverContent":{"generationComplete":true}}"#),
            vec![]
        );
    }

    #[test]
    fn provider_error_text_is_never_forwarded() {
        let ev = parse_gemini(
            r#"{"error":{"code":401,"message":"bad key=SECRET99 and the user said hello"}}"#,
        );
        let shown = format!("{ev:?}");
        assert!(
            !shown.contains("SECRET99") && !shown.contains("hello"),
            "{shown}"
        );
        let ev = parse_openai(
            r#"{"type":"error","error":{"code":"invalid_api_key","message":"Incorrect key sk-SECRET99"}}"#,
        );
        assert!(!format!("{ev:?}").contains("SECRET99"));
    }

    #[test]
    fn openai_setup_ack_detection() {
        assert!(openai_is_session_updated(
            r#"{"type":"session.updated","session":{}}"#
        ));
        assert!(!openai_is_session_updated(r#"{"type":"session.created"}"#));
        assert!(!openai_is_session_updated("[]"));
    }

    #[test]
    fn openai_cancel_with_no_active_response_is_not_an_error() {
        assert_eq!(
            parse_openai(
                r#"{"type":"error","error":{"type":"invalid_request_error","code":"response_cancel_not_active"}}"#
            ),
            vec![]
        );
    }

    #[test]
    fn parse_openai_events() {
        let p = parse_openai;
        assert_eq!(
            p(r#"{"type":"response.output_audio.delta","delta":"AAEC","item_id":"i"}"#),
            vec![LiveEvent::Audio {
                pcm16_base64: "AAEC".into()
            }]
        );
        assert_eq!(
            p(r#"{"type":"response.audio.delta","delta":"AAEC"}"#),
            vec![LiveEvent::Audio {
                pcm16_base64: "AAEC".into()
            }]
        );
        assert_eq!(
            p(r#"{"type":"response.output_audio_transcript.delta","delta":"Hel"}"#),
            vec![LiveEvent::ModelText {
                text: "Hel".into(),
                done: false
            }]
        );
        assert_eq!(
            p(r#"{"type":"response.output_audio_transcript.done","transcript":"Hello"}"#),
            vec![LiveEvent::ModelText {
                text: "Hello".into(),
                done: true
            }]
        );
        assert_eq!(
            p(r#"{"type":"conversation.item.input_audio_transcription.delta","delta":"hi"}"#),
            vec![LiveEvent::UserText {
                text: "hi".into(),
                done: false
            }]
        );
        assert_eq!(
            p(
                r#"{"type":"conversation.item.input_audio_transcription.completed","transcript":"hi there"}"#
            ),
            vec![LiveEvent::UserText {
                text: "hi there".into(),
                done: true
            }]
        );
        assert_eq!(
            p(r#"{"type":"input_audio_buffer.speech_started"}"#),
            vec![LiveEvent::Interrupted]
        );
        assert_eq!(
            p(
                r#"{"type":"response.done","response":{"usage":{"input_tokens":7,"output_tokens":9}}}"#
            ),
            vec![
                LiveEvent::TurnDone,
                LiveEvent::Usage {
                    input_tokens: Some(7),
                    output_tokens: Some(9)
                }
            ]
        );
        assert_eq!(
            p(r#"{"type":"response.done","response":{}}"#),
            vec![LiveEvent::TurnDone]
        );
        assert_eq!(
            p(
                r#"{"type":"error","error":{"type":"invalid_request_error","code":"invalid_api_key","message":"m"}}"#
            ),
            vec![error_event(LiveErrorCode::Auth)]
        );
        assert_eq!(
            p(r#"{"type":"error","error":{"code":"insufficient_quota"}}"#),
            vec![error_event(LiveErrorCode::Quota)]
        );
        assert_eq!(
            p(r#"{"type":"error","error":{"type":"rate_limit_error"}}"#),
            vec![error_event(LiveErrorCode::Quota)]
        );
        assert_eq!(
            p(r#"{"type":"error"}"#),
            vec![error_event(LiveErrorCode::Provider)]
        );
        assert_eq!(p(r#"{"type":"rate_limits.updated"}"#), vec![]);
        assert_eq!(p(r#"{"type":"response.output_audio.delta"}"#), vec![]);
        assert_eq!(p("garbage"), vec![]);
    }

    #[test]
    fn live_event_wire_shape() {
        let cases: Vec<(LiveEvent, Value)> = vec![
            (
                LiveEvent::Audio {
                    pcm16_base64: "AA==".into(),
                },
                json!({"kind": "audio", "pcm16_base64": "AA=="}),
            ),
            (
                LiveEvent::UserText {
                    text: "a".into(),
                    done: true,
                },
                json!({"kind": "user_text", "text": "a", "done": true}),
            ),
            (
                LiveEvent::ModelText {
                    text: "b".into(),
                    done: false,
                },
                json!({"kind": "model_text", "text": "b", "done": false}),
            ),
            (LiveEvent::Interrupted, json!({"kind": "interrupted"})),
            (LiveEvent::TurnDone, json!({"kind": "turn_done"})),
            (
                LiveEvent::Usage {
                    input_tokens: Some(1),
                    output_tokens: None,
                },
                json!({"kind": "usage", "input_tokens": 1, "output_tokens": null}),
            ),
            (
                LiveEvent::GoAway {
                    time_left_secs: Some(9),
                },
                json!({"kind": "go_away", "time_left_secs": 9}),
            ),
            (
                LiveEvent::Warning { remaining_secs: 60 },
                json!({"kind": "warning", "remaining_secs": 60}),
            ),
            (
                LiveEvent::Ended {
                    reason: LiveEndReason::Cap,
                },
                json!({"kind": "ended", "reason": "cap"}),
            ),
            (
                LiveEvent::Error {
                    code: LiveErrorCode::NoNetwork,
                    message: "m".into(),
                },
                json!({"kind": "error", "code": "no_network", "message": "m"}),
            ),
        ];
        for (ev, want) in cases {
            assert_eq!(serde_json::to_value(&ev).unwrap(), want);
        }
        for (r, s) in [
            (LiveEndReason::User, "user"),
            (LiveEndReason::Cap, "cap"),
            (LiveEndReason::Idle, "idle"),
            (LiveEndReason::Provider, "provider"),
            (LiveEndReason::Error, "error"),
            (LiveEndReason::Disabled, "disabled"),
        ] {
            assert_eq!(serde_json::to_value(r).unwrap(), json!(s));
        }
        for (c, s) in [
            (LiveErrorCode::NoNetwork, "no_network"),
            (LiveErrorCode::Auth, "auth"),
            (LiveErrorCode::Forbidden, "forbidden"),
            (LiveErrorCode::Quota, "quota"),
            (LiveErrorCode::Timeout, "timeout"),
            (LiveErrorCode::Provider, "provider"),
            (LiveErrorCode::Unknown, "unknown"),
        ] {
            assert_eq!(serde_json::to_value(c).unwrap(), json!(s));
        }
    }

    #[test]
    fn close_classification() {
        let frame = |code: CloseCode, reason: &str| CloseFrame {
            code,
            reason: reason.to_string().into(),
        };
        assert_eq!(classify_close(None), None);
        assert_eq!(classify_close(Some(&frame(CloseCode::Normal, ""))), None);
        assert_eq!(classify_close(Some(&frame(CloseCode::Away, "bye"))), None);
        assert_eq!(
            classify_close(Some(&frame(CloseCode::Error, "internal"))),
            Some(LiveErrorCode::Provider)
        );
        assert_eq!(
            classify_close(Some(&frame(CloseCode::Error, "Resource exhausted"))),
            Some(LiveErrorCode::Quota)
        );
        assert_eq!(
            classify_close(Some(&frame(CloseCode::Policy, "API key not valid"))),
            Some(LiveErrorCode::Auth)
        );
        assert_eq!(
            classify_close(Some(&frame(CloseCode::Policy, "Permission denied"))),
            Some(LiveErrorCode::Forbidden)
        );
    }

    // ---- session tests against a local scripted server --------------------

    struct Handshake {
        uri: String,
        auth: Option<String>,
    }

    type Ws = WebSocketStream<TcpStream>;

    /// Accepts one connection on 127.0.0.1 and hands it to `script`.
    #[allow(clippy::result_large_err, reason = "tungstenite's callback signature")]
    async fn spawn_fake_server<F, Fut>(script: F) -> SocketAddr
    where
        F: FnOnce(Ws, Handshake) -> Fut + Send + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut hs = None;
            let ws = accept_hdr_async(stream, |req: &Request, resp: Response| {
                hs = Some(Handshake {
                    uri: req.uri().to_string(),
                    auth: req
                        .headers()
                        .get("authorization")
                        .and_then(|v| v.to_str().ok())
                        .map(str::to_string),
                });
                Ok(resp)
            })
            .await
            .unwrap();
            script(ws, hs.unwrap()).await;
        });
        addr
    }

    /// Refuses the handshake with an HTTP status.
    #[allow(clippy::result_large_err, reason = "tungstenite's callback signature")]
    async fn spawn_reject_server(status: u16) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let _ = accept_hdr_async(stream, move |_: &Request, _: Response| {
                Err::<Response, ErrorResponse>(
                    tokio_tungstenite::tungstenite::http::Response::builder()
                        .status(status)
                        .body(None)
                        .unwrap(),
                )
            })
            .await;
        });
        addr
    }

    async fn next_text(ws: &mut Ws) -> String {
        loop {
            match ws.next().await.expect("client closed").expect("ws error") {
                Message::Text(t) => return t.as_str().to_string(),
                Message::Close(_) => panic!("unexpected close"),
                _ => {}
            }
        }
    }

    fn opts(addr: SocketAddr) -> SessionOptions {
        SessionOptions {
            endpoint: format!("ws://{addr}/live"),
            connect_timeout: Duration::from_secs(2),
            setup_timeout: Duration::from_secs(2),
            idle: Duration::from_secs(30),
        }
    }

    type Events = Arc<Mutex<Vec<LiveEvent>>>;

    fn sink() -> (Events, impl Fn(LiveEvent) + Send + Sync) {
        let events: Events = Arc::new(Mutex::new(Vec::new()));
        let e2 = events.clone();
        (events, move |ev| e2.lock().unwrap().push(ev))
    }

    async fn wait_for(events: &Events, pred: impl Fn(&[LiveEvent]) -> bool) {
        for _ in 0..200 {
            if pred(&events.lock().unwrap()) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("condition not met; events: {:?}", events.lock().unwrap());
    }

    fn limits(cap_ms: u64, warn_ms: u64) -> Limits {
        Limits {
            cap: Duration::from_millis(cap_ms),
            warn_before: Duration::from_millis(warn_ms),
        }
    }

    fn setup_complete() -> Message {
        Message::text(r#"{"setupComplete":{}}"#)
    }

    #[tokio::test]
    async fn gemini_session_streams_events_and_stops() {
        let (got_tx, got_rx) = oneshot::channel::<(String, String, Option<String>)>();
        let addr = spawn_fake_server(|mut ws, hs| async move {
            let setup = next_text(&mut ws).await;
            ws.send(setup_complete()).await.unwrap();
            ws.send(Message::text(
                r#"{"serverContent":{"modelTurn":{"parts":[{"inlineData":{"data":"AAEC"}}]},"outputTranscription":{"text":"hi"},"turnComplete":true}}"#,
            ))
            .await
            .unwrap();
            let audio = next_text(&mut ws).await;
            let _ = got_tx.send((setup, audio, hs.auth));
            // Keep the socket open until the client closes it.
            while ws.next().await.is_some() {}
        })
        .await;

        let (tx, rx) = mpsc::channel(8);
        let (ready_tx, ready_rx) = oneshot::channel::<Result<(), LiveError>>();
        let (events, emit) = sink();
        let ev2 = events.clone();
        let driver = async move {
            assert!(ready_rx.await.unwrap().is_ok());
            tx.send(SessionIn::Audio(vec![0, 1, 2, 3])).await.unwrap();
            wait_for(&ev2, |e| e.contains(&LiveEvent::TurnDone)).await;
            tx.send(SessionIn::Stop).await.unwrap();
        };
        let (reason, ()) = tokio::join!(
            run_with_cap(
                LiveProvider::Gemini,
                ApiKey::new(FAKE_KEY.into()),
                cfg(LiveProvider::Gemini),
                opts(addr),
                rx,
                &emit,
                Some(ready_tx),
                limits(30_000, 1_000)
            ),
            driver
        );
        assert_eq!(reason, LiveEndReason::User);
        let (setup, audio, auth) = got_rx.await.unwrap();
        assert!(setup.contains("\"setup\"") && setup.contains("models/test-model"));
        assert!(audio.contains("realtimeInput") && audio.contains("AAECAw=="));
        assert_eq!(auth, None, "Gemini key goes in the query, not a header");
        assert_eq!(
            *events.lock().unwrap(),
            vec![
                LiveEvent::Audio {
                    pcm16_base64: "AAEC".into()
                },
                LiveEvent::ModelText {
                    text: "hi".into(),
                    done: false
                },
                LiveEvent::TurnDone,
                LiveEvent::Ended {
                    reason: LiveEndReason::User
                },
            ]
        );
    }

    #[tokio::test]
    async fn gemini_key_travels_in_the_query_and_not_in_events() {
        let (uri_tx, uri_rx) = oneshot::channel::<String>();
        let addr = spawn_fake_server(|mut ws, hs| async move {
            let _ = uri_tx.send(hs.uri);
            let _ = next_text(&mut ws).await;
            ws.send(setup_complete()).await.unwrap();
            while ws.next().await.is_some() {}
        })
        .await;
        let (tx, rx) = mpsc::channel(8);
        let (events, emit) = sink();
        tx.send(SessionIn::Stop).await.unwrap();
        // Stop during setup ends with User and no key text anywhere.
        let reason = run_session(
            LiveProvider::Gemini,
            ApiKey::new(FAKE_KEY.into()),
            cfg(LiveProvider::Gemini),
            opts(addr),
            rx,
            &emit,
        )
        .await;
        assert_eq!(reason, LiveEndReason::User);
        let uri = uri_rx.await.unwrap();
        assert!(uri.ends_with(&format!("key={FAKE_KEY}")), "{uri}");
        assert!(!format!("{:?}", events.lock().unwrap()).contains(FAKE_KEY));
    }

    #[tokio::test]
    async fn setup_timeout_maps_to_timeout() {
        let addr = spawn_fake_server(|mut ws, _| async move {
            let _ = next_text(&mut ws).await;
            tokio::time::sleep(Duration::from_secs(5)).await; // never acknowledges
        })
        .await;
        let (_tx, rx) = mpsc::channel(8);
        let (ready_tx, ready_rx) = oneshot::channel::<Result<(), LiveError>>();
        let (events, emit) = sink();
        let mut o = opts(addr);
        o.setup_timeout = Duration::from_millis(200);
        let reason = run_session_notify(
            LiveProvider::Gemini,
            ApiKey::new(FAKE_KEY.into()),
            cfg(LiveProvider::Gemini),
            o,
            rx,
            &emit,
            Some(ready_tx),
        )
        .await;
        assert_eq!(reason, LiveEndReason::Error);
        assert_eq!(
            ready_rx.await.unwrap().unwrap_err().code,
            LiveErrorCode::Timeout
        );
        assert_eq!(
            *events.lock().unwrap(),
            vec![
                error_event(LiveErrorCode::Timeout),
                LiveEvent::Ended {
                    reason: LiveEndReason::Error
                }
            ]
        );
    }

    #[tokio::test]
    async fn handshake_401_maps_to_auth() {
        for (status, code) in [
            (401, LiveErrorCode::Auth),
            (403, LiveErrorCode::Forbidden),
            (429, LiveErrorCode::Quota),
            (500, LiveErrorCode::Provider),
        ] {
            let addr = spawn_reject_server(status).await;
            let (_tx, rx) = mpsc::channel(8);
            let (ready_tx, ready_rx) = oneshot::channel::<Result<(), LiveError>>();
            let (events, emit) = sink();
            let reason = run_session_notify(
                LiveProvider::Gemini,
                ApiKey::new(FAKE_KEY.into()),
                cfg(LiveProvider::Gemini),
                opts(addr),
                rx,
                &emit,
                Some(ready_tx),
            )
            .await;
            assert_eq!(reason, LiveEndReason::Error);
            assert_eq!(ready_rx.await.unwrap().unwrap_err().code, code);
            assert_eq!(events.lock().unwrap()[0], error_event(code));
        }
    }

    #[tokio::test]
    async fn refused_connection_maps_to_no_network() {
        // Bind then drop, so the port is closed.
        let addr = {
            let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
            l.local_addr().unwrap()
        };
        let (_tx, rx) = mpsc::channel(8);
        let (events, emit) = sink();
        let reason = run_session(
            LiveProvider::Openai,
            ApiKey::new(FAKE_KEY.into()),
            cfg(LiveProvider::Openai),
            opts(addr),
            rx,
            &emit,
        )
        .await;
        assert_eq!(reason, LiveEndReason::Error);
        assert_eq!(
            events.lock().unwrap()[0],
            error_event(LiveErrorCode::NoNetwork)
        );
    }

    #[tokio::test]
    async fn cap_warns_then_ends() {
        let addr = spawn_fake_server(|mut ws, _| async move {
            let _ = next_text(&mut ws).await;
            ws.send(setup_complete()).await.unwrap();
            while ws.next().await.is_some() {}
        })
        .await;
        let (_tx, rx) = mpsc::channel(8);
        let (events, emit) = sink();
        let t0 = tokio::time::Instant::now();
        let reason = run_with_cap(
            LiveProvider::Gemini,
            ApiKey::new(FAKE_KEY.into()),
            cfg(LiveProvider::Gemini),
            opts(addr),
            rx,
            &emit,
            None,
            limits(500, 300),
        )
        .await;
        assert_eq!(reason, LiveEndReason::Cap);
        assert!(
            t0.elapsed() >= Duration::from_millis(450),
            "{:?}",
            t0.elapsed()
        );
        let e = events.lock().unwrap();
        assert!(matches!(e[0], LiveEvent::Warning { .. }), "{e:?}");
        assert_eq!(
            e[1],
            LiveEvent::Ended {
                reason: LiveEndReason::Cap
            }
        );
        assert_eq!(e.len(), 2);
    }

    #[tokio::test]
    async fn cap_not_longer_than_warning_skips_the_warning() {
        let addr = spawn_fake_server(|mut ws, _| async move {
            let _ = next_text(&mut ws).await;
            ws.send(setup_complete()).await.unwrap();
            while ws.next().await.is_some() {}
        })
        .await;
        let (_tx, rx) = mpsc::channel(8);
        let (events, emit) = sink();
        let reason = run_with_cap(
            LiveProvider::Gemini,
            ApiKey::new(FAKE_KEY.into()),
            cfg(LiveProvider::Gemini),
            opts(addr),
            rx,
            &emit,
            None,
            limits(200, 200),
        )
        .await;
        assert_eq!(reason, LiveEndReason::Cap);
        assert_eq!(
            *events.lock().unwrap(),
            vec![LiveEvent::Ended {
                reason: LiveEndReason::Cap
            }]
        );
    }

    #[tokio::test]
    async fn a_stalled_send_is_given_up_on() {
        let mut stalled = Box::pin(futures_util::sink::unfold((), |(), _: Message| {
            std::future::pending::<Result<(), ()>>()
        }));
        let sent = send_within(&mut stalled, &json!({}), Duration::from_millis(50)).await;
        assert!(!sent);
    }

    #[tokio::test]
    async fn stop_is_not_held_up_by_a_stalled_socket() {
        let addr = spawn_fake_server(|mut ws, _| async move {
            let _ = next_text(&mut ws).await;
            ws.send(setup_complete()).await.unwrap();
            // Stop reading.
            tokio::time::sleep(Duration::from_secs(30)).await;
        })
        .await;
        let (tx, rx) = mpsc::channel(8);
        let (_events, emit) = sink();
        let (ready_tx, ready_rx) = oneshot::channel::<Result<(), LiveError>>();
        let driver = async move {
            ready_rx.await.unwrap().unwrap();
            let loud = 8_000i16.to_le_bytes().repeat(32_000);
            let deadline = Instant::now() + Duration::from_secs(2);
            while Instant::now() < deadline {
                if tx.try_send(SessionIn::Audio(loud.clone())).is_err() {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            }
            let stopped = Instant::now();
            timeout(Duration::from_secs(1), tx.send(SessionIn::Stop))
                .await
                .expect("stop was not accepted")
                .unwrap();
            (stopped, tx)
        };
        let session = async {
            let reason = run_with_cap(
                LiveProvider::Gemini,
                ApiKey::new(FAKE_KEY.into()),
                cfg(LiveProvider::Gemini),
                opts(addr),
                rx,
                &emit,
                Some(ready_tx),
                limits(30_000, 1_000),
            )
            .await;
            (reason, Instant::now())
        };
        let ((reason, ended), (stopped, _tx)) = tokio::join!(session, driver);
        assert_eq!(reason, LiveEndReason::User);
        assert!(
            ended - stopped < Duration::from_secs(4),
            "{:?}",
            ended - stopped
        );
    }

    #[tokio::test]
    async fn interrupting_a_reply_ends_its_playback_for_the_idle_timer() {
        let addr = spawn_fake_server(|mut ws, _| async move {
            let _ = next_text(&mut ws).await;
            ws.send(setup_complete()).await.unwrap();
            let reply = json!({"serverContent": {"modelTurn": {"parts": [
                {"inlineData": {"data": B64.encode(vec![0u8; 48 * 4000]), "mimeType": "audio/pcm;rate=24000"}}
            ]}}});
            ws.send(Message::text(reply.to_string())).await.unwrap();
            while ws.next().await.is_some() {}
        })
        .await;
        let (tx, rx) = mpsc::channel(4);
        let (events, emit) = sink();
        let ev2 = events.clone();
        let mut o = opts(addr);
        o.idle = Duration::from_millis(200);
        let t0 = Instant::now();
        let driver = async move {
            wait_for(&ev2, |e| !e.is_empty()).await;
            tx.send(SessionIn::Interrupt).await.unwrap();
            tx
        };
        let (reason, _tx) = tokio::join!(
            run_with_cap(
                LiveProvider::Gemini,
                ApiKey::new(FAKE_KEY.into()),
                cfg(LiveProvider::Gemini),
                o,
                rx,
                &emit,
                None,
                limits(10_000, 1_000)
            ),
            driver
        );
        assert_eq!(reason, LiveEndReason::Idle);
        assert!(t0.elapsed() < Duration::from_secs(3), "{:?}", t0.elapsed());
    }

    #[tokio::test]
    async fn idle_ends_the_session() {
        let addr = spawn_fake_server(|mut ws, _| async move {
            let _ = next_text(&mut ws).await;
            ws.send(setup_complete()).await.unwrap();
            while ws.next().await.is_some() {}
        })
        .await;
        let (_tx, rx) = mpsc::channel(8);
        let (events, emit) = sink();
        let mut o = opts(addr);
        o.idle = Duration::from_millis(200);
        let reason = run_with_cap(
            LiveProvider::Gemini,
            ApiKey::new(FAKE_KEY.into()),
            cfg(LiveProvider::Gemini),
            o,
            rx,
            &emit,
            None,
            limits(30_000, 1_000),
        )
        .await;
        assert_eq!(reason, LiveEndReason::Idle);
        assert_eq!(
            *events.lock().unwrap(),
            vec![LiveEvent::Ended {
                reason: LiveEndReason::Idle
            }]
        );
    }

    #[tokio::test]
    async fn a_silent_microphone_stream_still_goes_idle() {
        let addr = spawn_fake_server(|mut ws, _| async move {
            let _ = next_text(&mut ws).await;
            ws.send(setup_complete()).await.unwrap();
            while ws.next().await.is_some() {}
        })
        .await;
        let (tx, rx) = mpsc::channel(8);
        let (_events, emit) = sink();
        let mut o = opts(addr);
        o.idle = Duration::from_millis(200);
        // Room noise, well under the voice threshold, every 20 ms.
        let driver = async move {
            let noise = 40i16.to_le_bytes().repeat(320);
            while tx.send(SessionIn::Audio(noise.clone())).await.is_ok() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        let (reason, ()) = tokio::join!(
            run_with_cap(
                LiveProvider::Gemini,
                ApiKey::new(FAKE_KEY.into()),
                cfg(LiveProvider::Gemini),
                o,
                rx,
                &emit,
                None,
                limits(5_000, 1_000)
            ),
            driver
        );
        assert_eq!(reason, LiveEndReason::Idle);
    }

    #[tokio::test]
    async fn idle_time_counts_from_the_end_of_playback() {
        let addr = spawn_fake_server(|mut ws, _| async move {
            let _ = next_text(&mut ws).await;
            ws.send(setup_complete()).await.unwrap();
            // 600 ms of audio, delivered at once.
            let reply = json!({"serverContent": {"modelTurn": {"parts": [
                {"inlineData": {"data": B64.encode(vec![0u8; 48 * 600]), "mimeType": "audio/pcm;rate=24000"}}
            ]}}});
            ws.send(Message::text(reply.to_string())).await.unwrap();
            while ws.next().await.is_some() {}
        })
        .await;
        let (_tx, rx) = mpsc::channel(4);
        let (_events, emit) = sink();
        let mut o = opts(addr);
        o.idle = Duration::from_millis(200);
        let t0 = Instant::now();
        let reason = run_with_cap(
            LiveProvider::Gemini,
            ApiKey::new(FAKE_KEY.into()),
            cfg(LiveProvider::Gemini),
            o,
            rx,
            &emit,
            None,
            limits(5_000, 1_000),
        )
        .await;
        assert_eq!(reason, LiveEndReason::Idle);
        assert!(
            t0.elapsed() >= Duration::from_millis(780),
            "{:?}",
            t0.elapsed()
        );
    }

    #[test]
    fn only_sound_above_the_noise_floor_is_audible() {
        assert!(!is_audible(&[]));
        assert!(!is_audible(&499i16.to_le_bytes()));
        assert!(is_audible(&(-500i16).to_le_bytes()));
        assert!(is_audible(&i16::MIN.to_le_bytes()));
    }

    #[tokio::test]
    async fn user_audio_resets_the_idle_timer() {
        let addr = spawn_fake_server(|mut ws, _| async move {
            let _ = next_text(&mut ws).await;
            ws.send(setup_complete()).await.unwrap();
            while ws.next().await.is_some() {}
        })
        .await;
        let (tx, rx) = mpsc::channel(8);
        let (_events, emit) = sink();
        let mut o = opts(addr);
        o.idle = Duration::from_millis(300);
        let (ready_tx, ready_rx) = oneshot::channel::<Result<(), LiveError>>();
        let t0 = tokio::time::Instant::now();
        let driver = async move {
            ready_rx.await.unwrap().unwrap();
            for _ in 0..4 {
                tokio::time::sleep(Duration::from_millis(150)).await;
                let loud = 8_000i16.to_le_bytes().to_vec();
                tx.send(SessionIn::Audio(loud)).await.unwrap();
            }
            // tx stays alive: only idle can end the session now.
            tokio::time::sleep(Duration::from_secs(2)).await;
            drop(tx);
        };
        let (reason, ()) = tokio::join!(
            run_with_cap(
                LiveProvider::Gemini,
                ApiKey::new(FAKE_KEY.into()),
                cfg(LiveProvider::Gemini),
                o,
                rx,
                &emit,
                Some(ready_tx),
                limits(30_000, 1_000)
            ),
            driver
        );
        assert_eq!(reason, LiveEndReason::Idle);
        // 4 x 150 ms of audible audio, then 300 ms of silence.
        assert!(
            t0.elapsed() >= Duration::from_millis(850),
            "{:?}",
            t0.elapsed()
        );
    }

    #[tokio::test]
    async fn go_away_ends_with_provider() {
        let addr = spawn_fake_server(|mut ws, _| async move {
            let _ = next_text(&mut ws).await;
            ws.send(setup_complete()).await.unwrap();
            // Gemini sends JSON in binary frames.
            ws.send(Message::binary(
                br#"{"goAway":{"timeLeft":"20s"}}"#.to_vec(),
            ))
            .await
            .unwrap();
            while ws.next().await.is_some() {}
        })
        .await;
        let (_tx, rx) = mpsc::channel(8);
        let (events, emit) = sink();
        let reason = run_session(
            LiveProvider::Gemini,
            ApiKey::new(FAKE_KEY.into()),
            cfg(LiveProvider::Gemini),
            opts(addr),
            rx,
            &emit,
        )
        .await;
        assert_eq!(reason, LiveEndReason::Provider);
        assert_eq!(
            *events.lock().unwrap(),
            vec![
                LiveEvent::GoAway {
                    time_left_secs: Some(20)
                },
                LiveEvent::Ended {
                    reason: LiveEndReason::Provider
                }
            ]
        );
    }

    #[tokio::test]
    async fn provider_close_codes() {
        // (close frame, expected events after setup)
        type Case = (Option<(CloseCode, &'static str)>, Vec<LiveEvent>);
        let cases: Vec<Case> = vec![
            (
                Some((CloseCode::Error, "internal")),
                vec![
                    error_event(LiveErrorCode::Provider),
                    LiveEvent::Ended {
                        reason: LiveEndReason::Error,
                    },
                ],
            ),
            (
                Some((CloseCode::Error, "Resource exhausted")),
                vec![
                    error_event(LiveErrorCode::Quota),
                    LiveEvent::Ended {
                        reason: LiveEndReason::Error,
                    },
                ],
            ),
            (
                Some((CloseCode::Normal, "")),
                vec![LiveEvent::Ended {
                    reason: LiveEndReason::Provider,
                }],
            ),
        ];
        for (close, want) in cases {
            let addr = spawn_fake_server(move |mut ws, _| async move {
                let _ = next_text(&mut ws).await;
                ws.send(setup_complete()).await.unwrap();
                let frame = close.map(|(code, reason)| CloseFrame {
                    code,
                    reason: reason.to_string().into(),
                });
                let _ = ws.close(frame).await;
            })
            .await;
            let (_tx, rx) = mpsc::channel(8);
            let (events, emit) = sink();
            run_session(
                LiveProvider::Gemini,
                ApiKey::new(FAKE_KEY.into()),
                cfg(LiveProvider::Gemini),
                opts(addr),
                rx,
                &emit,
            )
            .await;
            assert_eq!(*events.lock().unwrap(), want);
        }
    }

    #[tokio::test]
    async fn provider_error_message_ends_the_session() {
        let addr = spawn_fake_server(|mut ws, _| async move {
            let _ = next_text(&mut ws).await;
            ws.send(setup_complete()).await.unwrap();
            ws.send(Message::text(
                r#"{"error":{"code":429,"status":"RESOURCE_EXHAUSTED","message":"x"}}"#,
            ))
            .await
            .unwrap();
            while ws.next().await.is_some() {}
        })
        .await;
        let (_tx, rx) = mpsc::channel(8);
        let (events, emit) = sink();
        let reason = run_session(
            LiveProvider::Gemini,
            ApiKey::new(FAKE_KEY.into()),
            cfg(LiveProvider::Gemini),
            opts(addr),
            rx,
            &emit,
        )
        .await;
        assert_eq!(reason, LiveEndReason::Error);
        assert_eq!(
            *events.lock().unwrap(),
            vec![
                error_event(LiveErrorCode::Quota),
                LiveEvent::Ended {
                    reason: LiveEndReason::Error
                }
            ]
        );
    }

    #[tokio::test]
    async fn openai_session_flow() {
        let (seen_tx, seen_rx) = oneshot::channel::<(String, String, String, Option<String>)>();
        let addr = spawn_fake_server(|mut ws, hs| async move {
            let update = next_text(&mut ws).await;
            ws.send(Message::text(r#"{"type":"session.updated","session":{}}"#))
                .await
                .unwrap();
            ws.send(Message::text(
                r#"{"type":"response.output_audio.delta","delta":"AAEC"}"#,
            ))
            .await
            .unwrap();
            let append = next_text(&mut ws).await;
            let cancel = next_text(&mut ws).await;
            let _ = seen_tx.send((update, append, cancel, hs.auth));
            while ws.next().await.is_some() {}
        })
        .await;
        let (tx, rx) = mpsc::channel(8);
        let (ready_tx, ready_rx) = oneshot::channel::<Result<(), LiveError>>();
        let (events, emit) = sink();
        let ev2 = events.clone();
        let driver = async move {
            ready_rx.await.unwrap().unwrap();
            wait_for(&ev2, |e| !e.is_empty()).await;
            tx.send(SessionIn::Audio(vec![0, 1, 2, 3])).await.unwrap();
            tx.send(SessionIn::Interrupt).await.unwrap();
            // Wait until the server has both frames before stopping.
            tokio::time::sleep(Duration::from_millis(200)).await;
            tx.send(SessionIn::Stop).await.unwrap();
        };
        let (reason, ()) = tokio::join!(
            run_with_cap(
                LiveProvider::Openai,
                ApiKey::new(FAKE_KEY.into()),
                cfg(LiveProvider::Openai),
                opts(addr),
                rx,
                &emit,
                Some(ready_tx),
                limits(30_000, 1_000)
            ),
            driver
        );
        assert_eq!(reason, LiveEndReason::User);
        let (update, append, cancel, auth) = seen_rx.await.unwrap();
        assert!(update.contains("session.update"));
        assert!(append.contains("input_audio_buffer.append") && append.contains("AAECAw=="));
        assert!(cancel.contains("response.cancel"));
        assert_eq!(auth.as_deref(), Some(&format!("Bearer {FAKE_KEY}")[..]));
        let e = events.lock().unwrap();
        assert_eq!(
            e[0],
            LiveEvent::Audio {
                pcm16_base64: "AAEC".into()
            }
        );
        assert_eq!(
            *e.last().unwrap(),
            LiveEvent::Ended {
                reason: LiveEndReason::User
            }
        );
        assert!(!format!("{e:?}").contains(FAKE_KEY));
    }

    #[tokio::test]
    async fn openai_setup_error_event_fails_start() {
        let addr = spawn_fake_server(|mut ws, _| async move {
            let _ = next_text(&mut ws).await;
            ws.send(Message::text(
                r#"{"type":"error","error":{"code":"invalid_api_key"}}"#,
            ))
            .await
            .unwrap();
            while ws.next().await.is_some() {}
        })
        .await;
        let (_tx, rx) = mpsc::channel(8);
        let (ready_tx, ready_rx) = oneshot::channel::<Result<(), LiveError>>();
        let (_events, emit) = sink();
        let reason = run_session_notify(
            LiveProvider::Openai,
            ApiKey::new(FAKE_KEY.into()),
            cfg(LiveProvider::Openai),
            opts(addr),
            rx,
            &emit,
            Some(ready_tx),
        )
        .await;
        assert_eq!(reason, LiveEndReason::Error);
        assert_eq!(
            ready_rx.await.unwrap().unwrap_err().code,
            LiveErrorCode::Auth
        );
    }

    #[tokio::test]
    async fn dropping_the_sender_stops_the_session() {
        let addr = spawn_fake_server(|mut ws, _| async move {
            let _ = next_text(&mut ws).await;
            ws.send(setup_complete()).await.unwrap();
            while ws.next().await.is_some() {}
        })
        .await;
        let (tx, rx) = mpsc::channel(8);
        let (ready_tx, ready_rx) = oneshot::channel::<Result<(), LiveError>>();
        let (_events, emit) = sink();
        let driver = async move {
            ready_rx.await.unwrap().unwrap();
            drop(tx);
        };
        let (reason, ()) = tokio::join!(
            run_session_notify(
                LiveProvider::Gemini,
                ApiKey::new(FAKE_KEY.into()),
                cfg(LiveProvider::Gemini),
                opts(addr),
                rx,
                &emit,
                Some(ready_tx),
            ),
            driver
        );
        assert_eq!(reason, LiveEndReason::User);
    }

    #[test]
    fn live_state_starts_idle() {
        let s = LiveState::default();
        assert!(s.active.lock().unwrap().is_none());
        assert!(!s.busy.load(std::sync::atomic::Ordering::SeqCst));
    }

    /// Real provider, real key from the environment, never from disk.
    /// `cargo test --lib network_live -- --ignored`
    #[tokio::test]
    #[ignore = "network"]
    async fn network_live_gemini_setup() {
        let Ok(key) = std::env::var("OLP_LIVE_TEST_KEY_GEMINI") else {
            return;
        };
        let (_tx, rx) = mpsc::channel(8);
        let (ready_tx, ready_rx) = oneshot::channel::<Result<(), LiveError>>();
        let (_events, emit) = sink();
        let (tx2, rx2) = (_tx, rx);
        let mut c = cfg(LiveProvider::Gemini);
        c.model = std::env::var("OLP_LIVE_TEST_MODEL").unwrap_or(c.model);
        let driver = async move {
            let ok = ready_rx.await.unwrap();
            let _ = tx2.send(SessionIn::Stop).await;
            ok
        };
        let (_, ok) = tokio::join!(
            run_session_notify(
                LiveProvider::Gemini,
                ApiKey::new(key),
                c,
                SessionOptions::for_endpoint(gemini_endpoint().to_string()),
                rx2,
                &emit,
                Some(ready_tx),
            ),
            driver
        );
        assert!(ok.is_ok(), "{ok:?}");
    }
}
