# Live conversation (online): implementation guide

Status: packages A, B, C and D are merged on main; package E (documents) is
done with this change. Spike S1 (real keys, a real microphone, a Linux desktop
with a Secret Service provider) is still pending, so every provider detail
marked UNVERIFIED below is still unconfirmed and nothing is released. Owner
decision recorded 2026-11-23.
Every repository claim below was checked against the files named in it on
that date. Provider wire formats and prices come from provider documentation
read on that date and are marked UNVERIFIED where a later spike must confirm
them. Where this guide and the code disagree, the code is right and the
disagreement is listed in section 6.

## 1. Purpose, non-goals, isolation rules

### Purpose

An optional screen where the learner talks with a cloud speech model, either
Google Gemini Live (first) or OpenAI Realtime (second), using the learner's
own API key. It is off by default and invisible until enabled in Settings.

### Non-goals

- No pronunciation scoring from the live feature. Local ASR and GOP scoring
  (`pronounce.rs`) stay the only pronunciation signal. Neither provider gives
  pronunciation scores.
- The live feature never writes to `attempts` or `sessions`, never feeds
  scoring, FSRS or stats, and never touches Practice, Review or Progress data.
- No backend server, no ephemeral-token broker, no account. The key is the
  learner's own and is used directly from Rust.
- No recording or saving of live audio. Transcripts stay in memory unless the
  learner saves them (saving is a later package, not in the first release).
- No live session in onboarding. No provider other than Gemini and OpenAI.
- No change to the Content Security Policy, to `capabilities/default.json`, or
  to any plugin permission.

### Isolation rules (must hold in every package)

1. Preference `live_enabled` defaults to false. Consent is a separate
   acknowledgement stored as a version number (`live_consented_version`).
2. No network call and no key read at startup, nor from Practice, Review,
   Progress or any scoring path. `live_status` reads the key-storage state
   only, never the key itself, and never opens a socket.
3. Microphone audio leaves the device only while a live session runs. A
   banner that says "Live: audio is leaving this device" with a Stop button is
   visible on every route while a session is active.
4. Enabled, but no network or no key: the message appears on the Live screen
   only. Every other screen is unchanged.
5. Transcripts live in memory unless the user saves them. Never log audio,
   transcripts or keys. Keys never appear in SQLite, `app_settings`, backups,
   diagnostics, logs or `get_preferences`.
6. A second live session is refused while one runs. Starting Practice
   recording while a live session runs is refused in the webview (the
   microphone is shared).

## 2. Work packages

Packages A, B and C have no file overlap except where noted. D depends on the
contract commit (B0). E can draft copy at once and finalise it after the spike.

### Recommended order

- Spike S0 (owner, desk and a Linux desktop with a Secret Service provider):
  keyring store availability, tokio-tungstenite handshake against a local
  server, `cargo deny` with the new crates. No provider key needed.
- Phase 1, in parallel:
  - A0: `live.rs` public types only (`LiveProvider`, `LiveScenario`,
    `LiveEvent`, `LiveConfig`, `LiveState`, `LiveError`), so B can compile.
  - A: pure builders and parsers, session task, cap and idle logic, tested
    against a local WebSocket server.
  - B0: the TypeScript contract commit (section 3): `types.ts`, `commands.ts`,
    `mock.ts`, `contract.test.ts` list, and the five new `Preferences` fields.
  - C: pure PCM helpers and the capture-graph extraction.
  - E: draft copy.
- Phase 2: B finishes the Rust commands and key storage on top of A0. D builds
  the UI against the mock.
- Phase 3: integration on the local fake server through the real Tauri app
  (headless, see section 4). Then spike S1 with real keys (owner).
- Phase 4: E finalises wording from the S1 results. The release is the owner's
  decision (AGENTS.md rules on tags and releases apply).

### Package A (done): Rust core (`src-tauri/src/live.rs`)

Goal: a provider-neutral session engine. It owns the socket, the hard cap and
the idle timeout. It does not use Tauri types: events leave through a plain
closure, as in `download.rs`. The consent check lives in the command layer
(package B), not here.

Files:
- create `src-tauri/src/live.rs`. Add `mod live;` in `lib.rs` (A0 only).
- `src-tauri/Cargo.toml`: add `tokio-tungstenite = { version = "0.30", default-features = false, features = ["connect", "native-tls"] }`, `futures-util = { version = "0.3", default-features = false, features = ["sink", "std"] }`, `base64 = "0.22"`. Extend the tokio feature list with `"net"` and `"io-util"`.
  Do not enable any `rustls` feature. Do not drop `"connect"`: without it
  `connect_async` does not exist (see section 6).

Types and signatures (derived from the code conventions; `serde` derives as
shown):

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LiveProvider { Gemini, Openai }

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LiveScenario { Conversation, Interview }

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LiveEvent {
    Audio { pcm16_base64: String },          // 24 kHz mono PCM16 LE, base64
    UserText { text: String, done: bool },
    ModelText { text: String, done: bool },
    Interrupted,
    TurnDone,
    Usage { input_tokens: Option<u64>, output_tokens: Option<u64> },
    GoAway { time_left_secs: Option<u64> },
    Warning { remaining_secs: u64 },
    Ended { reason: LiveEndReason },
    Error { code: LiveErrorCode, message: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveEndReason { User, Cap, Idle, Provider, Error, Disabled }

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveErrorCode { NoNetwork, Auth, Forbidden, Quota, Timeout, Provider, Unknown }

pub struct LiveConfig {
    pub provider: LiveProvider,
    pub model: String,            // from prefs, never from the webview
    pub scenario: LiveScenario,
    pub max_minutes: u32,         // already clamped by prefs::sanitize
}

/// Never Debug-printed, never serialized. Manual Debug prints "ApiKey(***)".
pub struct ApiKey(String);

pub enum SessionIn { Audio(Vec<u8>), Interrupt, Stop }   // Audio = PCM16 LE bytes

pub struct LiveState { /* Mutex<Option<ActiveSession>>, busy flag, Arc<dyn KeyStore> (B) */ }
```

Pure functions (no I/O; unit-tested with fixtures):

```rust
pub fn gemini_endpoint() -> &'static str;   // wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent
pub fn openai_endpoint(model: &str) -> String; // wss://api.openai.com/v1/realtime?model=<model>
pub fn gemini_setup(cfg: &LiveConfig) -> serde_json::Value;
pub fn gemini_audio_frame(pcm16_le: &[u8]) -> serde_json::Value;   // input 16 kHz
pub fn openai_session_update(cfg: &LiveConfig) -> serde_json::Value;
pub fn openai_audio_append(pcm16_le: &[u8]) -> serde_json::Value;  // input 24 kHz
pub fn openai_cancel_response() -> serde_json::Value;
pub fn openai_truncate(item_id: &str, content_index: u32, audio_end_ms: u32) -> serde_json::Value;
pub fn parse_gemini(text: &str) -> Vec<LiveEvent>;
pub fn parse_openai(text: &str) -> Vec<LiveEvent>;
pub fn map_http_status(status: u16) -> LiveErrorCode;   // 401 Auth, 403 Forbidden, 429 Quota, else Provider
pub fn redact(msg: &str) -> String;   // strips any "key=..." query value and any "Bearer ..."
```

Session task:

```rust
pub struct SessionOptions { pub endpoint: String, pub connect_timeout: Duration, pub setup_timeout: Duration, pub idle: Duration }

pub async fn run_session(
    provider: LiveProvider,
    key: ApiKey,
    cfg: LiveConfig,
    opts: SessionOptions,
    rx: tokio::sync::mpsc::Receiver<SessionIn>,
    emit: &(dyn Fn(LiveEvent) + Send + Sync),
) -> LiveEndReason;
```

Behaviour:
- Connect with `tokio_tungstenite::connect_async` (native-tls). Send the setup
  message. For Gemini, wait for `setupComplete` before returning from the
  start path; for OpenAI, send `session.update` and wait for the update
  acknowledgement. Setup timeout is 15 s. Connect timeout is 15 s.
- Cap: `cfg.max_minutes * 60` seconds, measured with `tokio::time::Instant`.
  At `cap - 60` s emit `Warning { remaining_secs: 60 }`. At the cap emit
  `Ended { reason: Cap }` and close.
- Idle: default 120 s with no user speech and no model reply ends the session
  with `Ended { reason: Idle }`. Silent microphone frames do not count: speech
  is a frame with a peak above about -36 dBFS, or a provider transcript.
  The time counts from the end of a reply's playback, not from its arrival.
- `GoAway` from Gemini: emit `GoAway`, then end with `Ended { reason: Provider }`
  in v1. Resumption is out of scope for v1.
- Provider close with code 1011 or a Gemini "resource exhausted" error maps to
  `Error { code: Quota or Provider }`.
- Never log frames, audio, transcripts or the key.

Tests (inline `#[cfg(test)] mod tests`, per repo convention):
- Fixture tests for every builder and parser: an exact `serde_json::Value`
  comparison for each builder, and for each parser an input JSON string
  producing an exact `Vec<LiveEvent>`.
- `ApiKey` Debug does not contain the key text.
- `redact` removes a `key=` value and a `Bearer` token.
- Serialization shape test for every `LiveEvent` variant
  (`serde_json::to_value`), modelled on `update_event_wire_shape` in
  `updates.rs`.
- Session tests against a local server: `#[cfg(test)] async fn spawn_fake_server(script) -> SocketAddr`, a `tokio::net::TcpListener` on
  `127.0.0.1:0` and `tokio_tungstenite::accept_async`. Cases: setup succeeds;
  setup times out; 401 at handshake maps to `Auth`; cap fires (use
  `max_minutes` small via `SessionOptions` or a test-only constructor, because
  `max_minutes` is clamped to at least 1 minute in prefs); idle fires; a Stop
  message ends with `User`.
- The endpoint is a `SessionOptions` field. It is not read from an environment
  variable in release builds (same rule as `updates::endpoint_override`, which
  pins the one legal override).
- Real-provider tests, if any, are named `network_live_*` and marked
  `#[ignore = "network"]`, reading the key from an environment variable
  (`OLP_LIVE_TEST_KEY_GEMINI` / `OLP_LIVE_TEST_KEY_OPENAI`), never from disk.

Acceptance:
- `cargo test` passes with no network. The fake-server tests need only
  loopback.
- The `tokio` features include `net` and `io-util`.
- `cargo tree -e normal` shows `native-tls` and no `rustls`, `ring` or
  `aws-lc` crates (section 4).

### Package B (done): key storage, preferences, IPC commands, mock and contract tests

Goal: the keychain-backed key store, the five preferences, the eight commands,
and the TypeScript contract. B0 (the contract commit) comes first, because
package D needs it.

B0 files (TypeScript only):
- `src/ipc/types.ts`: the types in section 3, and the five `Preferences`
  fields below.
- `src/ipc/commands.ts`: the eight wrappers, following `installUpdate` for the
  channel and `setIpc` for swapping.
- `src/ipc/mock.ts`: implementations that mirror the backend's refusals (see
  "Mock fidelity" below), and `sanitizePrefs` additions.
- `src/ipc/contract.test.ts`: add the eight new names to the hard-coded sorted
  list in "exposes exactly the commands the backend registers" (line 46 of
  that file). That test fails until this is done, by design.

B files (Rust):
- create `src-tauri/src/live_keys.rs`: the store behind a trait, so tests use a
  fake.

```rust
pub const KEYRING_SERVICE: &str = "com.offline.practice.live";

pub enum KeyStorage { Keychain, Session, None }

pub trait KeyStore: Send + Sync {
    fn available(&self) -> bool;                        // keychain usable right now
    fn get(&self, p: LiveProvider) -> Result<Option<ApiKey>, String>;
    fn set(&self, p: LiveProvider, key: &ApiKey) -> Result<KeyStorage, String>;
    fn clear(&self, p: LiveProvider) -> Result<(), String>;
}
pub struct KeyringStore;       // keyring::Entry::new(KEYRING_SERVICE, p.as_str())
pub struct MemoryStore { /* Mutex<HashMap<LiveProvider, String>> */ }   // session-only and tests
```

Key-storage rules:
- Use the keychain when `keyring::Entry::store_status()` is `Ok(())`. Otherwise
  keep the key in `MemoryStore` for this run only and report
  `KeyStorage::Session`. No plaintext file in v1 (section 5, open question).
- `keyring` error `NoEntry` maps to `Ok(None)`. Other errors are returned as a
  short message with no key text.

- `prefs.rs`: add `live_enabled: bool`, `live_provider: LiveProvider` (stored as
  "gemini"/"openai"; keep as `String` in `Preferences` to match the other
  string prefs), `live_model: String`, `live_consented_version: i64`,
  `live_max_minutes: i64`. Mark each `#[serde(default...)]` so an old webview
  still saves. Defaults: false, "gemini", the recommended Gemini model id
  (UNVERIFIED, section 5), 0, 10. `sanitize`: unknown provider becomes
  "gemini"; model must match `^[A-Za-z0-9._-]{1,64}$` else the default;
  `live_max_minutes` clamps to 1..=30; `live_consented_version` clamps to
  0..=1000. Update `KEYS` (12 to 17 entries) and the `save` pairs array (its
  type is `[(&str, String); 12]`, so the compiler forces the change). Extend
  the `load` mapping for each new field.
- Diagnostics: no change needed. `diagnostics::render` lists preferences by
  name and does not dump the struct. Add a test that a set key never appears in
  `save_diagnostics` output (the render function is the one to test).

Commands (in `lib.rs`, next to `update_info`/`check_for_update`; registered
in `generate_handler!` after `restart_app`):

```rust
#[tauri::command] async fn live_status(state: State<'_, AppState>, db: State<'_, DbInstances>) -> Result<LiveStatus, String>;
#[tauri::command] async fn live_set_key(provider: LiveProvider, key: String, state: State<'_, AppState>) -> Result<LiveStatus, String>;
#[tauri::command] async fn live_clear_key(provider: LiveProvider, state: State<'_, AppState>) -> Result<LiveStatus, String>;
#[tauri::command] async fn live_test_key(provider: LiveProvider, state: State<'_, AppState>) -> Result<LiveKeyTest, String>;
#[tauri::command] async fn live_start(provider: LiveProvider, scenario: LiveScenario, channel: Channel<LiveEvent>, state: State<'_, AppState>, db: State<'_, DbInstances>) -> Result<LiveStarted, String>;
#[tauri::command] async fn live_send_audio(request: tauri::ipc::Request<'_>, state: State<'_, AppState>) -> Result<(), String>;
#[tauri::command] async fn live_interrupt(session_id: String, state: State<'_, AppState>) -> Result<(), String>;
#[tauri::command] async fn live_stop(session_id: String, state: State<'_, AppState>) -> Result<(), String>;
```

Rules:
- `live_start` order: (1) load prefs; refuse with `LIVE_DISABLED:` if
  `live_enabled` is false; (2) refuse with `LIVE_CONSENT_REQUIRED:` unless
  `live_consented_version >= LIVE_CONSENT_VERSION` (a `const` in `live.rs`,
  starting at 1); (3) refuse with `LIVE_BUSY:` if a session runs; (4) refuse
  with `LIVE_NO_KEY:` if the store has no key for the provider; only then (5)
  open the socket. The refusals happen before any request is built, as in
  `check_for_update`. Mirror this order in the mock and test it.
- `live_send_audio` reads `request.body()` as `InvokeBody::Raw(bytes)` and the
  session id from the `x-live-session` header (`request.headers()`). A
  mismatch or no session gives `LIVE_NO_SESSION:`. Use `try_send` on the
  session's `mpsc::Sender`, drop frames when full, and never queue unboundedly.
- `set_preferences` (existing command): when the saved `live_enabled` is false,
  stop any running live session before returning. Add a test.
- `live_test_key` is called only from an explicit button. It performs one
  authenticated REST request (model list) with a 10 s timeout. Prefer a header
  for the Gemini key (`x-goog-api-key`, UNVERIFIED in the spike); if a query
  parameter must be used, redact the URL in every error.
- `LiveStatus` (snake_case fields, like `UpdateInfo`): `enabled`,
  `consent_current`, `consented_version`, `provider`, `model`, `max_minutes`,
  `keychain_available`, `active`, `keys: Vec<KeyState>` where `KeyState` is
  `{ provider, has_key, storage }`. Never a key value, never a masked prefix.

`AppState` gains one field, `pub live: crate::live::LiveState`, and `run()`
passes `live: Default::default()` or the constructed value in the managed
`AppState` block (near line 1791). `mod live;` and `mod live_keys;` go in the
module list.

Mock fidelity (`mock.ts`, pinned in `contract.test.ts` "mock fidelity"):
- `liveStart` refuses with the same prefix and order as above. Assert the
  refusal text and that the call is still recorded in `mock.calls`.
- `liveSetKey` returns status with `has_key: true` and never echoes the key.
- `liveStatus` before any key: `keys` all `has_key: false`, `storage: "none"`.
- `sanitizePrefs` mirrors the five new clamps and the provider and model
  rules.

Tests (Rust): key store trait with `MemoryStore`; preference round-trip and
defaults (follow `check_updates_defaults_off_and_round_trips`); sanitize
clamps; `live_start` consent order with the fake connector (no socket opened
when disabled or unconsented: assert the connector call count is zero); a key
never appears in prefs, diagnostics or `status`.

Tests (TypeScript): contract list; mock fidelity as above; `sanitizePrefs`
for the new fields.

Acceptance: no key or socket at startup; `live_status` never returns the key;
`contract.test.ts` passes; the three Rust checks in section 4 are green.

### Package C (done): webview audio (`src/lib/audio/pcm.ts`, `src/app/liveCapture.ts`, `src/app/livePlayer.ts`)

Goal: streaming capture in 20 to 100 ms frames at the rate `live_start`
returns, and gapless 24 kHz playback with flush on interruption.

Findings that shape this package (from the code):
- `lib/audio/resample.ts` cannot be reused for streaming or for 24 kHz.
  `resampledFrameCount` and `resampleTo16k` hard-code `TARGET_SAMPLE_RATE` (16000),
  and `resampleTo16k` renders the whole buffer through `OfflineAudioContext`.
  Add a new pure `StreamResampler` in `pcm.ts`. Do not change `resample.ts`
  (its tests are the contract for the recorder).
- `app/recorder.ts` keeps its capture helpers private: `WORKLET_SOURCE`,
  `captureWithWorklet`, `captureWithScriptProcessor` and the `Capture` type.
  `liveCapture` needs the same worklet path, with its watchdog and
  ScriptProcessor fallback. Do not copy them. Move them into
  `src/app/captureGraph.ts` (exported `startCaptureGraph(ctx, stream, push)`
  returning `{ detach(), node }`), and have `recorder.ts` import it. The
  recorder's exported contract (`createRecorder`, `Recording`, `MAX_RECORDING_MS`,
  `WORKLET_WATCHDOG_MS`) does not change, and `recorder.test.ts` must pass
  without edits. This refactor is C's first commit.
- `lib/audio/player.ts` plays WAV blobs through `HTMLAudioElement`. It cannot
  play a PCM stream. `livePlayer.ts` uses `AudioContext` and
  `AudioBufferSourceNode`. This is a documented exception to the rule in
  AGENTS.md that all audio plays through `createClipPlayer` (package E must
  record it).
- Starting Practice recording stops clip playback (AGENTS.md). Starting a live
  session must stop `createClipPlayer` instances in any mounted route and must
  block `createRecorder().start` while a session runs.
- `recorder.ts` requests `echoCancellation: true`, `sampleRate: {ideal: 16000}`,
  `channelCount: {ideal: 1}` and, when set, `deviceId: {ideal}`. `liveCapture`
  must send the same constraints. It creates its `AudioContext` at the device
  rate (as `recorder.ts` does) and resamples in `StreamResampler`.

Files:
- create `src/lib/audio/pcm.ts`:
  - `floatToPcm16(input: Float32Array): Int16Array`: clamp to [-1, 1], scale by 32767, round.
  - `pcm16ToBytes(samples: Int16Array): Uint8Array` (little-endian on all
    supported hosts; add a runtime check and a big-endian byte swap if needed).
  - `bytesToBase64(bytes: Uint8Array): string` and `base64ToBytes(s: string): Uint8Array`
    (chunked, not `String.fromCharCode(...bigArray)`).
  - `class StreamResampler { constructor(fromRate: number, toRate: number); push(chunk: Float32Array): Float32Array; flush(): Float32Array }`:
    stateful across chunks, no drift, no per-chunk edge artefacts. Use linear
    interpolation with the fractional read position carried across calls.
    Document the quality limit in a comment (section 5).
  - `class FrameSplitter { constructor(sampleRate: number, frameMs: number); push(samples: Int16Array): Int16Array[] }`.
    Frames are 20 ms (320 samples at 16 kHz, 480 at 24 kHz) by default.
- create `src/app/liveCapture.ts`:
  `startLiveCapture(opts: { deviceId?: string; inputSampleRate: number; onFrame(bytes: Uint8Array): void; onLevel?(peak: number): void }): Promise<{ stop(): Promise<void> }>`.
  Uses `startCaptureGraph`. Stops tracks and closes the context on `stop`.
- create `src/app/livePlayer.ts`:
  `createLivePlayer(): { push(pcm16Base64: string): void; flush(): void; close(): Promise<void> }`.
  Sample rate 24000. Schedules `AudioBufferSourceNode`s back to back, keeps a
  scheduled end time, and `flush()` stops every scheduled source and resets the
  time cursor (the `interrupted` event calls it).

Tests (vitest, pure first):
- `floatToPcm16`: 1.0 gives 32767, -1.0 gives -32767, 2.0 clamps, 0.5 gives 16384 (round half up is fine; state the rule in the test).
- Base64 round trip for lengths 0, 1, 2, 3 and 4096 bytes.
- `StreamResampler` 48000 to 16000: feeding 1000 chunks of 480 frames gives
  exactly 160000 output frames within ±1; 16000 to 24000 likewise. Chunked
  output equals one-shot output within 1 sample. Passthrough when the rates match.
- `FrameSplitter`: 16 kHz with 100 ms input gives five 320-sample frames; a
  partial frame is kept until the next push.
- `liveCapture`: stubs as in `recorder.test.ts` (FakeContext, FakeWorkletNode,
  `navigator.mediaDevices.getUserMedia`). Assert constraints, that `onFrame`
  receives PCM16 at `inputSampleRate`, and that `stop` releases tracks.
- `livePlayer`: a fake `AudioContext` records `start(time)` calls; assert the
  gapless schedule and that `flush` stops all sources.

Acceptance: `npm test` passes. `recorder.test.ts` unchanged and green. A
headless manual check is listed in section 4.

### Package D (done): UI (`src/routes/Live.tsx`, Settings section, consent, banner, nav)

Goal: the learner can enable the feature, consent, add a key, start, watch
the transcript, stop, and never be surprised by audio leaving the machine.

Files:
- create `src/routes/Live.tsx`. A route with an `<h1>` (focus moves there on
  navigation, per `App.tsx`), a scenario picker, Start and Stop buttons, a
  transcript list (`<ol>`, no live region of its own), an elapsed timer, and
  one `role="alert"` for its error notice (the established pattern).
- create `src/components/LiveConsent.tsx`: the consent text (copy below) with
  an explicit checkbox or button. On accept, write `live_consented_version`
  through `setPreferences`. Not a route.
- create `src/components/LiveBanner.tsx`: rendered by `App.tsx` while a session
  is active, on every route. Text: "Live: audio is leaving this device." Button:
  "Stop". Use `role="region"` with `aria-label="Live session"`. Do not add a
  second `role="status"` or `role="log"` (AGENTS.md allows one toast region,
  one log, and one alert per route). Announce start and stop through the
  existing `announce` prop.
- create `src/app/liveState.ts`: a Preact signal `liveEnabled` and
  `liveActive`, so App and Settings share state without prop drilling. Settings
  sets it on save; App sets it from `getPreferences` at startup (the read
  already happens there).
- `src/app/router.ts`: `ROUTES` gains `"live"` (line 10). `parseRoute` then
  accepts `#/live`. `App.tsx` renders the Live route only when `liveEnabled`
  is true, otherwise it navigates to `practice`.
- `src/app/App.tsx`: the `NAV` array (line 16) gets a Live item, shown only
  when `liveEnabled`. The nav uses the existing `ready` flag pattern.
- `src/lib/globalKeys.ts`: `GO_TARGETS` (line 55) gains `l: "live"`. Existing
  keys are `p r d s ,`. Update `KeyboardHelp.tsx` and its test.
- `src/routes/Settings.tsx`: a new section "Live conversation (online)" after
  the "Updates" section (line 550) and before "Appearance". Contents: the
  enable checkbox (off by default); the provider select (Gemini, OpenAI); the
  model id (text field, validated as in prefs); the max minutes number
  (`NumberSetting` pattern, saves on change); key fields per provider with
  "Save key", "Remove key" and "Test key" buttons (`live_test_key` only on
  click); the status line from `live_status` ("Key saved in your system keychain" /
  "Key kept for this session only, because no keychain is available" /
  "No key"); and the consent text.

Copy rules (organisation rule: no "AI", "chatbot", "bot", "automation",
"algorithm" or "machine learning" in customer-facing copy; no emojis; no
apologies or hedging on pricing):

Consent text (draft; finalise after spike S1 and checking the current provider
terms):

"Live conversation sends what you say, from your microphone, and the spoken
replies to Google (Gemini) or OpenAI, whichever you choose, while a session
runs. It uses your own API key, so the provider bills you directly. This app
does not store the audio. The provider's terms apply. Under Google's free
tier, Google may use the content to improve its products. Live conversation
does not score your pronunciation; Practice does that on this computer. You
can turn this off here at any time."

Settings copy, first sentence of the Updates section: the existing text says
"This app only goes online to download the speech models you ask for." It is
already wrong (update checks exist, `updates.rs`). Fix it in this package.

Tests:
- `Settings.test.tsx`: the section is absent from the enable path until
  enabled; saving a key calls `liveSetKey` and the key text is cleared from the
  DOM afterwards; `Test key` is not called on render; consent writes the version.
- `Live.test.tsx`: disabled state redirects; no key shows the message on this
  screen only; Start calls `liveStart` with the scenario and renders
  transcript events; Stop calls `liveStop`; a second Start is refused by the
  mock.
- `App.test.tsx`: the nav item appears only when enabled; the banner appears
  while `liveActive`.
- `globalKeys.test.ts`: `g` then `l` navigates to live.
- Accessibility: `expectNoA11yViolations` (from `src/test/axe.ts`) on Live,
  the consent dialog and the new Settings section. The colour pairs are
  checked by `scripts/contrast.mjs`; any new token pair must pass it.

Acceptance: `npm test` passes; no emoji; the banner is present on every route
while a session runs; no network call in any test that is not a Live test.

### Package E (done): documentation (CHANGELOG, README, SECURITY, CONTRIBUTING, AGENTS.md)

Done 2026-11-23 for everything except `deny.toml`'s header comment, which is
still the old "one HTTPS host" text (it lives with the code, not the
documents). Wording that depends on provider facts stays labelled UNVERIFIED
until spike S1.

These promises are false once the feature ships, and must change in the same
change as the feature:

- `SECURITY.md`, "What this app does and does not do" (lines 13 to 23): "never
  transmitted" and "exactly two situations" both become false. Add a third
  situation: a live session sends microphone audio and spoken replies to the
  provider the user chose, only while a session runs, with the user's key.
  Name the hosts (`generativelanguage.googleapis.com`, `api.openai.com`).
- `SECURITY.md` line 126 ("`connect-src` does not include any remote origin
  ... the webview cannot reach the network at all"): still true. Keep it, and
  say that the live socket is opened from Rust.
- `SECURITY.md`: a new section on key storage (keychain, session-only fallback,
  never in the database, never in backups or diagnostics) and on the consent
  rules.
- `README.md` line 17 ("Offline by default ... the only network requests are
  downloading the models, and checking github.com ..."): rewrite to name the
  live feature as off by default and requiring the user's own key.
- `CONTRIBUTING.md` "Scope" section (lines 6 to 18): the paragraph says audio off the
  machine is out of scope and that the only network requests are model
  downloads and update checks. Replace it with the live feature's rules: opt in,
  own key, a SECURITY.md entry for any new host.
- `CHANGELOG.md` `[Unreleased]`: an Added entry.
- `AGENTS.md` (untracked): the command count (63 becomes 71), the module list
  (`live`, `live_keys`), the dependency pins (tokio-tungstenite, keyring), the
  documented carve-out from "all audio plays through `createClipPlayer`", the
  `KEYS` size (12 becomes 17), and the test counts after the change. The first
  opening paragraph (line 3, "All ML is on-device") needs a qualifier.
- `deny.toml` header comment (lines 1 to 9) says the app "talks to one HTTPS
  host". Update it with the live hosts. Owned by A.

Acceptance: the documents agree with `live_status`, the consent text and
`LIVE_*` error prefixes. A reader can find where the key lives and which hosts
are contacted.

## 3. The IPC contract (single authoritative table)

Argument names are camelCase in JavaScript and snake_case in Rust (Tauri maps
them). Return values serialize as written: snake_case fields, as every other
payload in the repository (`UpdateInfo`, `Preferences`). Event payloads from
the channel use `kind` tags in snake_case.

| Rust command | JS wrapper (`Ipc` member) | JS args | Returns | Notes |
|---|---|---|---|---|
| `live_status` | `liveStatus()` | none | `LiveStatus` | no key, no socket |
| `live_set_key` | `liveSetKey(provider, key)` | `provider`, `key` | `LiveStatus` | key never echoed |
| `live_clear_key` | `liveClearKey(provider)` | `provider` | `LiveStatus` | |
| `live_test_key` | `liveTestKey(provider)` | `provider` | `LiveKeyTest` | explicit click only |
| `live_start` | `liveStart(provider, scenario, onEvent)` | `provider`, `scenario`, `channel` | `LiveStarted` | channel carries `LiveEvent` |
| `live_send_audio` | `liveSendAudio(sessionId, pcm16)` | body: raw bytes; header `x-live-session` | `void` | raw body, not JSON |
| `live_interrupt` | `liveInterrupt(sessionId)` | `sessionId` | `void` | |
| `live_stop` | `liveStop(sessionId)` | `sessionId` | `void` | |

Types (TypeScript, in `src/ipc/types.ts`; Rust mirrors in `live.rs` and `lib.rs`):

```ts
export type LiveProvider = "gemini" | "openai";
export type LiveScenario = "conversation" | "interview";
export type LiveStorage = "keychain" | "session" | "none";
export type LiveEndReason = "user" | "cap" | "idle" | "provider" | "error" | "disabled";
export type LiveErrorCode = "no_network" | "auth" | "forbidden" | "quota" | "timeout" | "provider" | "unknown";

export type KeyState = { provider: LiveProvider; has_key: boolean; storage: LiveStorage };

export type LiveStatus = {
  enabled: boolean;
  consent_current: boolean;
  consented_version: number;
  provider: LiveProvider;
  model: string;
  max_minutes: number;
  keychain_available: boolean;
  active: boolean;
  keys: KeyState[];
};

export type LiveKeyTest = { ok: boolean; code: LiveErrorCode | null };

export type LiveStarted = { session_id: string; input_sample_rate: number; output_sample_rate: number };
// input_sample_rate: 16000 (Gemini), 24000 (OpenAI). output_sample_rate: 24000 for both.

export type LiveEvent =
  | { kind: "audio"; pcm16_base64: string }
  | { kind: "user_text"; text: string; done: boolean }
  | { kind: "model_text"; text: string; done: boolean }
  | { kind: "interrupted" }
  | { kind: "turn_done" }
  | { kind: "usage"; input_tokens: number | null; output_tokens: number | null }
  | { kind: "go_away"; time_left_secs: number | null }
  | { kind: "warning"; remaining_secs: number }
  | { kind: "ended"; reason: LiveEndReason }
  | { kind: "error"; code: LiveErrorCode; message: string };
```

Preferences (`Preferences` in `types.ts`, `Preferences` in `prefs.rs`), added
with `#[serde(default)]` in Rust:

| Field | Type | Default | Clamp / rule |
|---|---|---|---|
| `live_enabled` | boolean | false | anything but true is false |
| `live_provider` | string | "gemini" | "gemini" or "openai" |
| `live_model` | string | recommended Gemini id (UNVERIFIED) | `^[A-Za-z0-9._-]{1,64}$` |
| `live_consented_version` | number | 0 | 0..=1000 |
| `live_max_minutes` | number | 10 | 1..=30 |

Error prefixes (the frontend matches the prefix, as with `UPDATE_*`):
`LIVE_DISABLED:`, `LIVE_CONSENT_REQUIRED:`, `LIVE_NO_KEY:`, `LIVE_BUSY:`,
`LIVE_NO_SESSION:`, `LIVE_PROVIDER:` (followed by an error code). No prefix
may contain key text, a URL with a key, or audio.

Events: none are emitted through `app.emit`. Everything goes through the
`Channel<LiveEvent>` passed to `live_start`, which is the pattern
`install_update` uses. The `AppEvents` type in `events.ts` is unchanged.

## 4. Verification checklist

Environment (this machine):

```bash
cd /home/saf1/Documents/Projects/offline-language-practice
export PATH="$HOME/.local/bin:$PATH"          # cmake lives here; espeak build needs it
export CARGO_TARGET_DIR="$HOME/.cache/olpmain" # keep the path short (espeak 160-byte limit)
mkdir -p "$CARGO_TARGET_DIR/debug/build/deps" "$CARGO_TARGET_DIR/debug/build/examples"
```

Run from the repository root (AGENTS.md "Commands"):

```bash
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --locked --all-targets
npm test                       # tsc --noEmit && vitest run
npx vite build
cargo deny --manifest-path src-tauri/Cargo.toml check
```

Dependency invariants (must print nothing for the first command, and show
native-tls only for the second):

```bash
cargo tree --manifest-path src-tauri/Cargo.toml --target all -e normal --prefix none \
  | grep -E '^(rustls|aws-lc-rs|aws-lc-sys|ring) v'
cargo tree --manifest-path src-tauri/Cargo.toml --target all -e normal -i native-tls
```

Notes on those invariants: the current `rustls-pki-types` crate is present
through `reqwest` 0.13. It is a types-only crate, not a TLS stack. A grep for
`rustls ` (with a trailing space, as in AGENTS.md) would not match it, so use
the anchored pattern above. Checked on 2026-11-23 in a scratch crate that
copies the repository's lockfile: adding `tokio-tungstenite` 0.30 with
`native-tls` and `keyring` 4.2 introduced no `ring`, `aws-lc` or `rustls`
crate into the normal tree.

Other checks:
- `cargo deny` is installed (0.20.2). New crates must have licences on the
  allow-list in `deny.toml`. `tokio-tungstenite` is MIT and `keyring` is MIT OR
  Apache-2.0, both allowed. `zbus`, `secret-service` and the rest of the
  keyring tree were not yet checked against the allow-list; run it.
- MSRV is 1.94 (set by `sqlx` 0.9). `tokio-tungstenite` 0.30 declares 1.85 and
  `keyring` 4.2 declares 1.88, both below the floor. The CI MSRV job also runs `cargo check --locked`.
- `Cargo.lock` changes with the new dependencies. Commit it with the code.
- No workflow file changes are expected. If one changes, run `actionlint`
  (it is not installed on this machine; install it first).

Headless UI check (AGENTS.md "Gotchas": never open windows on the owner's
desktop, never use `DISPLAY=:0`):
- Use a private `weston --backend=headless --socket=<name>` and scratch XDG
  directories. `scripts/screenshot.sh` is the worked example.
- Confirm: the Live nav item is absent while disabled; enabling it shows the
  section; the banner appears while a fake session runs (fake server, package
  A test server behind a dev switch, or the mock in the Vite preview).

Manual checks that cannot run in CI (section 5): live capture on each OS,
speaker echo, provider calls.

## 5. Open questions and UNVERIFIED items

These need a real key, a microphone, or a decision from the owner. Nothing
here blocks package A, B0, C or D from starting; each blocks only the step
named.

1. Gemini endpoint and key transport. The endpoint in the notes
   (`wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent`)
   was not confirmed on the overview page read on 2026-11-23. Confirm on the
   WebSocket guide. Confirm whether the key can go in a header
   (`x-goog-api-key`) for the WebSocket handshake; if not, the query parameter
   is used and every error is redacted. Blocks: A integration.
2. Gemini model ids. The notes name `gemini-3.8-live` (recommended),
   `gemini-3.8-live-extended-thinking` and `gemini-3.1-flash-live-preview`. The
   page read on 2026-11-23 did not list them. Confirm the names and the
   `thinkingLevel` field before setting the default. Blocks: default value of
   `live_model`.
3. Gemini wire format and limits: the `setup` message, `setupComplete`, the
   `realtimeInput.audio` frame and its mime type (notes: `audio/pcm;rate=16000`),
   `serverContent` shapes for transcripts and `interrupted`, `GoAway` with
   `timeLeft`, the audio-only 15-minute limit without compression, the
   connection lifetime, and whether `contextWindowCompression` and
   `sessionResumption` are needed. Confirmed on the overview page: input is
   16-bit little-endian PCM at 16 kHz, output is 16-bit little-endian PCM at
   24 kHz. Everything else is UNVERIFIED.
4. OpenAI Realtime wire format. Confirmed on the WebSocket page read on
   2026-11-23: the URL `wss://api.openai.com/v1/realtime?model=gpt-realtime-2.1`
   and the `Authorization: Bearer` header. Not confirmed: the `session.update`
   audio shape (the notes say `{"type":"session.update","session":{"type":"realtime",...}}`
   with `audio/pcm` at 24 kHz), the input-append event name, the output delta
   and transcript event names, the truncate and cancel events, and the session
   limit (notes: 60 minutes). Two documentation pages gave conflicting event
   names (`input_audio_buffer.append` in the notes; `session.input_audio.append`
   on another page), so the spike must read the live event list. Blocks: B
   parsers for OpenAI.
5. OpenAI transcription field: the notes say the input transcription setting
   name is UNVERIFIED. Blocks: user transcript for OpenAI.
6. Prices. The notes list per-token prices (Gemini audio in $3.00, audio out
   $12.00 per 1M tokens; OpenAI 2.1 audio in $32, out $64). They are
   UNVERIFIED and this guide recommends no price in the UI for v1. Show elapsed
   time and the cap only. If a cost figure is added later, label it an estimate
   with a last-checked date, and check the organisation's pricing rules first.
7. Provider data terms. The consent text says Google's free tier may use
   content to improve its products (from the notes). Confirm against the
   current terms before release.
8. keyring on Linux. `keyring` 4.2 uses `zbus-secret-service-keyring-store` on
   Linux (verified in the registry source and the dependency tree). It needs a
   running Secret Service provider on the session D-Bus. On a headless machine
   or a desktop without one, `store_status()` returns an error and the session
   fallback applies. Not compiled yet. Spike S0 must test: GNOME Keyring or
   KWallet present; absent; locked. macOS and Windows backends are unverified
   on this machine.
9. Plaintext key file. Not recommended for v1. If the owner wants a 0600 file
   fallback, that is a separate decision with a confirmation step.
10. Audio. Confirm on a real microphone: WebKitGTK support for
    `AudioWorklet` in the Tauri webview on Linux (the existing recorder already
    relies on it, with a ScriptProcessor fallback); echo with speakers and
    barge-in (`echoCancellation: true` is requested, but its quality is not
    measured); latency; resampler quality for 48 kHz to 24 kHz (linear
    interpolation is what the first version uses; upgrade if the spike shows
    audible artefacts).
11. Scenario content. `conversation` and `interview` are proposals. The system
    prompts are owner decisions and are not written here.
12. Idle timeout (recommended 120 s), maximum minutes (recommended default 10,
    range 1 to 30), and the 60-second warning are recommendations to confirm.
13. Live with Practice recording. This guide refuses a second microphone user.
    Confirm that refusal rather than auto-stopping one side.
14. Consent trust. Consent is a preference the webview writes, like
    `check_updates`. Rust trusts it, as the updater does. The webview is the
    app's own code, so this matches the existing trust model.

## 6. Where the notes and the code disagree (the code wins)

Settled by the merged code (2026-11-23): items 1 to 4, 12 and 13 below are
now facts in `Cargo.toml`, `lib.rs` and `prefs.rs`. The tree has no `rustls`,
`aws-lc-rs`, `aws-lc-sys` or `ring` crate (checked with the anchored grep in
AGENTS.md). Four further points the code settled are items 16 to 19 at the end.

1. `tokio-tungstenite` features: the notes say `default-features=false` with
   `native-tls` only. In the crate source (0.30.0), `connect_async` exists only
   with the `connect` feature, which also enables `tokio/net`. Use
   `features = ["connect", "native-tls"]`.
2. `tokio` features: `Cargo.toml` enables `rt-multi-thread, sync, time, fs, macros`.
   It does not enable `net` or `io-util`. The WebSocket crate needs `io-util`
   and `connect` needs `net`. Add both explicitly.
3. The TLS invariant. The grep in AGENTS.md (`aws-lc|rustls `) still passes
   today, but `rustls-pki-types` is in the normal tree through `reqwest`
   0.13, and the literal `ring ` pattern now false-matches `keyring`. Use the
   anchored pattern in section 4 (now also in AGENTS.md).
4. `keyring` "UNVERIFIED which features build": the dependency tree of 4.2.0
   with the default `v1` feature is known (zbus on Linux, native APIs on
   macOS and Windows, no rustls). It now compiles in this repository; how it
   behaves against a real Secret Service, Keychain or Credential Manager is
   still for spike S0.
5. Resampling. The notes ask whether `lib/audio/resample` generalises. It does
   not (section 2, package C).
6. Live events. The notes suggest global events (`live-audio`, `live-state`,
   and so on). This guide uses one `Channel<LiveEvent>` per session, which is
   the pattern `install_update` and `download_models` use, and which avoids
   global listeners.
7. The IPC comment in `src/ipc/commands.ts` says binary "must travel as a
   Channel-transported Uint8Array; a plain Vec<u8> argument would arrive as a
   number[]". The code does the opposite on input: `transcribePcm` passes the
   `Uint8Array` as an object field (`pcmBytes`), and `transcribe_pcm_channel`
   takes `pcm_bytes: Vec<u8>`. The serializer turns a nested `Uint8Array` into
   a JSON number array (`Array.from`, verified in Tauri 2.11.6's
   `scripts/process-ipc-message-fn.js`). Only a top-level `ArrayBuffer` or
   typed array becomes a raw body. The live audio input in section 3 uses a raw
   body for that reason. The existing comment is wrong and should be fixed
   when the ASR path is next touched.
8. `Settings.tsx` Updates copy says "This app only goes online to download the
   speech models you ask for." It is already inaccurate, because update checks
   exist (package D fixes it).
9. `src-tauri/deny.toml` header says the app "talks to one HTTPS host". The
   live feature adds two hosts (package E).
10. `sanitizePrefs` in `mock.ts` checks `mic_device_id.trim().length > 256`
    (UTF-16 code units). `prefs.rs` checks `chars().count()`. They differ only
    for characters outside the Basic Multilingual Plane. Use `[...s].length` in
    the mock for the new fields and when touching this line.
11. The notes say `recorder.ts` can be reused for streaming. It cannot be used
    as is: it buffers all chunks and exposes only `stop()`. Its capture helpers
    are private (section 2, package C).
12. The notes say "63 commands". Verified: `generate_handler!` in `lib.rs`
    registers 63 names, and the set matches the `#[tauri::command]` functions.
    After this change it is 71.
13. The notes say the preferences struct is extended with live fields and no
    migration. Verified: `app_settings` is key/value, and `prefs::load` falls
    back per key, so no SQL migration is needed. The `KEYS` array and the `save`
    array have fixed sizes, so the compiler enforces the update.
14. The AGENTS.md rule that all audio plays through `createClipPlayer` cannot
    hold for a PCM stream. This is a documented exception (section 2, package
    C).
15. The notes say `live_start{provider,scenario}` and do not say where the model
    comes from. This guide takes the model from preferences only, so the webview
    cannot choose an arbitrary model id.
16. Plaintext fallback: none. Without a usable keychain the key is held in
    memory for the run (`live_keys.rs`, `MemoryStore`), which closes
    section 5 item 9.
17. Gemini key transport: the session connection puts the key in a `key=`
    query parameter (`build_request` in `live.rs`) and every error is
    redacted. Test key sends `x-goog-api-key` as a header to a model-list URL.
    Both remain UNVERIFIED until S1 (section 5 item 1).
18. `live_test_key` makes an HTTPS request, so it is gated like a start
    (enabled and consented) and is reachable only from the Test key button.
19. Limits in the code: idle timeout 120 s, warning 60 s before the cap,
    connect and setup timeouts 15 s, maximum minutes clamped 1 to 30 with
    default 10, consent version 1 (`LIVE_CONSENT_VERSION`).
