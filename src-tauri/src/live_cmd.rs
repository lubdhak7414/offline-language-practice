//! The logic behind the eight `live_*` commands, free of Tauri types so every
//! gate can be tested without an app. `lib.rs` holds the thin
//! `#[tauri::command]` wrappers (guide section 2, package B).
//!
//! Isolation rules enforced here, in Rust, regardless of what the webview
//! does: a session starts only when `live_enabled` is on and the consent
//! version is current; nothing reads a key or opens a socket before those
//! gates pass; `status` never reads a key; one session at a time; and a key is
//! never echoed, logged or put in an error.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{mpsc, oneshot};

use crate::live::{
    check_start_gates, gemini_endpoint, openai_endpoint, run_session_notify, ActiveSession, ApiKey,
    LiveConfig, LiveEndReason, LiveError, LiveErrorCode, LiveEvent, LiveProvider, LiveScenario,
    LiveState, SessionIn, SessionOptions, ERR_NO_KEY, ERR_NO_SESSION, ERR_PROVIDER,
    LIVE_CONSENT_VERSION,
};
use crate::live_keys::KeyStorage;
use crate::prefs::Preferences;

/// Frames waiting for the socket. At 20 ms a frame this is ~5 s of audio;
/// beyond it frames are dropped, never queued without bound.
const AUDIO_QUEUE: usize = 256;
/// Largest audio body accepted: far above 100 ms of 24 kHz PCM16 (4.8 KB).
const MAX_AUDIO_BYTES: usize = 256 * 1024;
/// How long stop/interrupt wait for room in a full queue.
const CONTROL_WAIT: Duration = Duration::from_secs(1);
const MAX_KEY_CHARS: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct KeyState {
    pub provider: LiveProvider,
    pub has_key: bool,
    pub storage: KeyStorage,
}

/// What Settings and the Live screen need. Never a key, never a masked prefix.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct LiveStatus {
    pub enabled: bool,
    pub consent_current: bool,
    pub consented_version: i64,
    pub provider: LiveProvider,
    pub model: String,
    pub max_minutes: i64,
    pub keychain_available: bool,
    pub active: bool,
    pub keys: Vec<KeyState>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct LiveKeyTest {
    pub ok: bool,
    pub code: Option<LiveErrorCode>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct LiveStarted {
    pub session_id: String,
    pub input_sample_rate: u32,
    pub output_sample_rate: u32,
}

pub fn provider_from_pref(s: &str) -> LiveProvider {
    if s == "openai" {
        LiveProvider::Openai
    } else {
        LiveProvider::Gemini
    }
}

fn code_str(c: LiveErrorCode) -> String {
    serde_json::to_value(c)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| "unknown".into())
}

fn provider_error(code: LiveErrorCode) -> String {
    format!("{ERR_PROVIDER} {}", code_str(code))
}

fn active_id(live: &LiveState) -> Option<String> {
    live.active
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .as_ref()
        .map(|a| a.id.clone())
}

/// `live_status`: preferences plus where each key is kept. Reads no key and
/// opens no socket.
pub fn status(live: &LiveState, prefs: &Preferences) -> LiveStatus {
    let keys = [LiveProvider::Gemini, LiveProvider::Openai]
        .into_iter()
        .map(|provider| {
            // A keychain that cannot answer is reported as "no key".
            let storage = live.keys.storage(provider).unwrap_or(KeyStorage::None);
            KeyState {
                provider,
                has_key: storage != KeyStorage::None,
                storage,
            }
        })
        .collect();
    LiveStatus {
        enabled: prefs.live_enabled,
        consent_current: prefs.live_consented_version >= LIVE_CONSENT_VERSION,
        consented_version: prefs.live_consented_version,
        provider: provider_from_pref(&prefs.live_provider),
        model: prefs.live_model.clone(),
        max_minutes: prefs.live_max_minutes,
        keychain_available: live.keys.available(),
        active: active_id(live).is_some(),
        keys,
    }
}

/// A key is one printable-ASCII token. Anything else (empty, spaces, a pasted
/// line break) could not be sent as a header or query value anyway.
fn clean_key(raw: &str) -> Result<ApiKey, String> {
    let k = raw.trim();
    if k.is_empty() || k.len() > MAX_KEY_CHARS || !k.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("that does not look like an API key".into());
    }
    Ok(ApiKey::new(k.to_string()))
}

/// `live_set_key`. The text is not echoed, in the result or in an error.
pub fn set_key(live: &LiveState, provider: LiveProvider, raw: String) -> Result<(), String> {
    let key = clean_key(&raw)?;
    drop(raw);
    live.keys.set(provider, &key)?;
    Ok(())
}

/// `live_clear_key`.
pub fn clear_key(live: &LiveState, provider: LiveProvider) -> Result<(), String> {
    live.keys.clear(provider)
}

// ---- live_test_key ---------------------------------------------------------

fn key_test_url(provider: LiveProvider) -> &'static str {
    match provider {
        LiveProvider::Gemini => {
            "https://generativelanguage.googleapis.com/v1beta/models?pageSize=1"
        }
        LiveProvider::Openai => "https://api.openai.com/v1/models",
    }
}

/// One authenticated model-list request with a 10 s limit. The key travels in
/// a header (so no URL ever carries it), redirects are refused (so a header
/// cannot follow one to another host) and no error text is forwarded.
pub async fn test_key_at(
    provider: LiveProvider,
    key: &ApiKey,
    url: &str,
    limit: Duration,
) -> LiveKeyTest {
    let fail = |code| LiveKeyTest {
        ok: false,
        code: Some(code),
    };
    let Ok(client) = reqwest::Client::builder()
        .timeout(limit)
        .redirect(reqwest::redirect::Policy::none())
        .build()
    else {
        return fail(LiveErrorCode::Unknown);
    };
    let (name, text) = match provider {
        // UNVERIFIED (guide section 5, item 1): the header spelling.
        LiveProvider::Gemini => ("x-goog-api-key", key.expose().to_string()),
        LiveProvider::Openai => ("authorization", format!("Bearer {}", key.expose())),
    };
    let Ok(mut value) = reqwest::header::HeaderValue::from_str(&text) else {
        return fail(LiveErrorCode::Auth);
    };
    value.set_sensitive(true);
    match client.get(url).header(name, value).send().await {
        Ok(resp) if resp.status().is_success() => LiveKeyTest {
            ok: true,
            code: None,
        },
        // Google answers a malformed key with 400, not 401 (UNVERIFIED).
        Ok(resp) if resp.status().as_u16() == 400 => fail(LiveErrorCode::Auth),
        Ok(resp) => fail(crate::live::map_http_status(resp.status().as_u16())),
        Err(e) if e.is_timeout() => fail(LiveErrorCode::Timeout),
        Err(e) if e.is_connect() => fail(LiveErrorCode::NoNetwork),
        Err(_) => fail(LiveErrorCode::Unknown),
    }
}

/// `live_test_key`: refused unless live is enabled and consented, like a
/// start, because it sends the key to the provider. Called only from the
/// explicit button.
pub async fn test_key(
    live: &LiveState,
    prefs: &Preferences,
    provider: LiveProvider,
) -> Result<LiveKeyTest, String> {
    check_start_gates(
        prefs.live_enabled,
        prefs.live_consented_version,
        false,
        true,
    )?;
    let key = live
        .keys
        .get(provider)
        .map_err(|e| format!("{ERR_NO_KEY} {e}"))?
        .ok_or_else(|| format!("{ERR_NO_KEY} no key saved for this provider"))?;
    Ok(test_key_at(
        provider,
        &key,
        key_test_url(provider),
        Duration::from_secs(10),
    )
    .await)
}

// ---- live_start / audio / interrupt / stop ---------------------------------

/// Releases the start-in-flight flag when dropped, if this start claimed it.
struct BusyClaim<'a>(Option<&'a AtomicBool>);

impl<'a> BusyClaim<'a> {
    fn claim(flag: &'a AtomicBool) -> (Self, bool) {
        let won = flag
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok();
        (BusyClaim(won.then_some(flag)), !won)
    }
}

impl Drop for BusyClaim<'_> {
    fn drop(&mut self) {
        if let Some(f) = self.0 {
            f.store(false, Ordering::SeqCst);
        }
    }
}

fn clear_active_if(live: &LiveState, id: &str) {
    let mut slot = live.active.lock().unwrap_or_else(|p| p.into_inner());
    if slot.as_ref().is_some_and(|a| a.id == id) {
        *slot = None;
    }
}

/// `live_start`. Order, as in the guide: disabled, consent, busy, no key; only
/// then is the key read and the socket opened. Returns once the provider has
/// accepted the setup. `options` replaces the provider endpoint in tests.
pub async fn start(
    live: &Arc<LiveState>,
    prefs: &Preferences,
    provider: LiveProvider,
    scenario: LiveScenario,
    emit: Arc<dyn Fn(LiveEvent) + Send + Sync>,
    options: Option<SessionOptions>,
) -> Result<LiveStarted, String> {
    let (_claim, claim_lost) = BusyClaim::claim(&live.busy);
    let running = claim_lost || active_id(live).is_some();
    // The first three gates, before anything touches the key store.
    check_start_gates(
        prefs.live_enabled,
        prefs.live_consented_version,
        running,
        true,
    )?;
    let key = live
        .keys
        .get(provider)
        .map_err(|e| format!("{ERR_NO_KEY} {e}"))?;
    check_start_gates(
        prefs.live_enabled,
        prefs.live_consented_version,
        false,
        key.is_some(),
    )?;
    let key = key.expect("checked by the gate above");

    let cfg = LiveConfig {
        provider,
        model: prefs.live_model.clone(),
        scenario,
        max_minutes: u32::try_from(prefs.live_max_minutes).unwrap_or(1).max(1),
    };
    let opts = options.unwrap_or_else(|| {
        SessionOptions::for_endpoint(match provider {
            LiveProvider::Gemini => gemini_endpoint().to_string(),
            LiveProvider::Openai => openai_endpoint(&cfg.model),
        })
    });

    let id = uuid::Uuid::new_v4().to_string();
    let disabled = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel::<SessionIn>(AUDIO_QUEUE);
    let (ready_tx, ready_rx) = oneshot::channel::<Result<(), LiveError>>();
    // Registered before the task runs, so a session that ends at once still
    // finds its slot to clear.
    *live.active.lock().unwrap_or_else(|p| p.into_inner()) = Some(ActiveSession {
        id: id.clone(),
        tx,
        disabled: disabled.clone(),
    });

    let (live2, id2) = (live.clone(), id.clone());
    tokio::spawn(async move {
        let (live3, id3) = (live2.clone(), id2.clone());
        let forward = move |ev: LiveEvent| {
            let ev = match ev {
                LiveEvent::Ended { reason } => {
                    // Free the slot before the webview hears the end, so a
                    // Start sent in reaction to it is not refused as busy.
                    clear_active_if(&live3, &id3);
                    LiveEvent::Ended {
                        reason: if reason == LiveEndReason::User && disabled.load(Ordering::SeqCst)
                        {
                            LiveEndReason::Disabled
                        } else {
                            reason
                        },
                    }
                }
                other => other,
            };
            emit(ev);
        };
        run_session_notify(provider, key, cfg, opts, rx, &forward, Some(ready_tx)).await;
        clear_active_if(&live2, &id2);
    });

    match ready_rx.await {
        Ok(Ok(())) => Ok(LiveStarted {
            session_id: id,
            input_sample_rate: provider.input_sample_rate(),
            output_sample_rate: provider.output_sample_rate(),
        }),
        Ok(Err(e)) => {
            clear_active_if(live, &id);
            Err(provider_error(e.code))
        }
        Err(_) => {
            clear_active_if(live, &id);
            Err(provider_error(LiveErrorCode::Unknown))
        }
    }
}

fn no_session() -> String {
    format!("{ERR_NO_SESSION} no matching live session is running")
}

/// `live_send_audio`: a raw PCM16 body plus the session id from the
/// `x-live-session` header. Never blocks and never queues without bound: a
/// frame that finds the queue full is dropped.
pub fn send_audio(live: &LiveState, session: Option<&str>, pcm: &[u8]) -> Result<(), String> {
    if pcm.len() > MAX_AUDIO_BYTES {
        return Err("live audio frame is too large".into());
    }
    let slot = live.active.lock().unwrap_or_else(|p| p.into_inner());
    let Some(active) = slot.as_ref().filter(|a| Some(a.id.as_str()) == session) else {
        return Err(no_session());
    };
    match active.tx.try_send(SessionIn::Audio(pcm.to_vec())) {
        Ok(()) | Err(mpsc::error::TrySendError::Full(_)) => Ok(()),
        Err(mpsc::error::TrySendError::Closed(_)) => Err(no_session()),
    }
}

async fn control(live: &LiveState, session_id: &str, msg: SessionIn) -> Result<(), String> {
    let tx = {
        let slot = live.active.lock().unwrap_or_else(|p| p.into_inner());
        slot.as_ref()
            .filter(|a| a.id == session_id)
            .map(|a| a.tx.clone())
    };
    let Some(tx) = tx else {
        return Err(no_session());
    };
    match tokio::time::timeout(CONTROL_WAIT, tx.send(msg)).await {
        Ok(Ok(())) => Ok(()),
        // Closed: the session just ended. Timed out: the queue stayed full.
        _ => Err(no_session()),
    }
}

/// `live_interrupt`.
pub async fn interrupt(live: &LiveState, session_id: &str) -> Result<(), String> {
    control(live, session_id, SessionIn::Interrupt).await
}

/// `live_stop`. The session says `Ended { user }` through its channel.
pub async fn stop(live: &LiveState, session_id: &str) -> Result<(), String> {
    control(live, session_id, SessionIn::Stop).await
}

/// After `set_preferences` has saved: end a running session if live is now
/// off or consent is no longer current. The final event says `disabled`.
/// Returns whether a session was told to stop.
pub fn stop_if_not_allowed(live: &LiveState, saved: &Preferences) -> bool {
    if saved.live_enabled && saved.live_consented_version >= LIVE_CONSENT_VERSION {
        return false;
    }
    let taken = live.active.lock().unwrap_or_else(|p| p.into_inner()).take();
    let Some(session) = taken else {
        return false;
    };
    session.disabled.store(true, Ordering::SeqCst);
    // A full queue is fine: dropping the sender below ends the session too.
    let _ = session.tx.try_send(SessionIn::Stop);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live_keys::{KeyStore, MemoryStore};
    use futures_util::{SinkExt, StreamExt};
    use std::net::SocketAddr;
    use std::sync::Mutex;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio_tungstenite::tungstenite::Message;

    const SECRET: &str = "AIzaSy-test-secret-value-1234";

    fn on() -> Preferences {
        Preferences {
            live_enabled: true,
            live_consented_version: LIVE_CONSENT_VERSION,
            ..Preferences::default()
        }
    }

    fn state_with_key(provider: LiveProvider) -> Arc<LiveState> {
        let live = Arc::new(LiveState::new(Arc::new(MemoryStore::new())));
        live.keys
            .set(provider, &ApiKey::new(SECRET.into()))
            .unwrap();
        live
    }

    /// A key store that counts reads, to prove a refusal never touched it.
    struct Counting {
        inner: MemoryStore,
        gets: std::sync::atomic::AtomicUsize,
        storages: std::sync::atomic::AtomicUsize,
    }

    impl Counting {
        fn new() -> Arc<Self> {
            Arc::new(Counting {
                inner: MemoryStore::new(),
                gets: 0.into(),
                storages: 0.into(),
            })
        }
        fn gets(&self) -> usize {
            self.gets.load(Ordering::SeqCst)
        }
    }

    impl KeyStore for Counting {
        fn available(&self) -> bool {
            self.inner.available()
        }
        fn storage(&self, p: LiveProvider) -> crate::live_keys::KeyResult<KeyStorage> {
            self.storages.fetch_add(1, Ordering::SeqCst);
            self.inner.storage(p)
        }
        fn get(&self, p: LiveProvider) -> crate::live_keys::KeyResult<Option<ApiKey>> {
            self.gets.fetch_add(1, Ordering::SeqCst);
            self.inner.get(p)
        }
        fn set(&self, p: LiveProvider, k: &ApiKey) -> crate::live_keys::KeyResult<KeyStorage> {
            self.inner.set(p, k)
        }
        fn clear(&self, p: LiveProvider) -> crate::live_keys::KeyResult<()> {
            self.inner.clear(p)
        }
    }

    type Events = Arc<Mutex<Vec<LiveEvent>>>;

    fn sink() -> (Events, Arc<dyn Fn(LiveEvent) + Send + Sync>) {
        let events: Events = Arc::new(Mutex::new(Vec::new()));
        let e2 = events.clone();
        (events, Arc::new(move |ev| e2.lock().unwrap().push(ev)))
    }

    async fn wait_for(events: &Events, pred: impl Fn(&[LiveEvent]) -> bool) {
        for _ in 0..300 {
            if pred(&events.lock().unwrap()) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("condition not met; events: {:?}", events.lock().unwrap());
    }

    async fn wait_idle(live: &LiveState) {
        for _ in 0..300 {
            if active_id(live).is_none() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("session slot never cleared");
    }

    /// A local Gemini-shaped server: accepts one socket, acks the setup, then
    /// reports each text frame it receives and keeps the socket open until the
    /// client closes it.
    async fn spawn_server() -> (SocketAddr, mpsc::UnboundedReceiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
            let mut acked = false;
            while let Some(Ok(m)) = ws.next().await {
                if let Message::Text(t) = m {
                    let _ = tx.send(t.as_str().to_string());
                    if !acked {
                        acked = true;
                        ws.send(Message::text(r#"{"setupComplete":{}}"#))
                            .await
                            .unwrap();
                    }
                }
            }
        });
        (addr, rx)
    }

    fn opts(addr: SocketAddr) -> SessionOptions {
        SessionOptions {
            endpoint: format!("ws://{addr}/live"),
            connect_timeout: Duration::from_secs(2),
            setup_timeout: Duration::from_secs(2),
            idle: Duration::from_secs(30),
        }
    }

    // ---- status ------------------------------------------------------------

    #[test]
    fn status_reports_state_and_reads_no_key() {
        let counting = Counting::new();
        let live = LiveState::new(counting.clone());
        let st = status(&live, &Preferences::default());
        assert!(!st.enabled && !st.consent_current && !st.active);
        assert_eq!(st.provider, LiveProvider::Gemini);
        assert_eq!(st.model, crate::prefs::DEFAULT_LIVE_MODEL);
        assert_eq!(st.max_minutes, 10);
        assert_eq!(
            st.keys,
            vec![
                KeyState {
                    provider: LiveProvider::Gemini,
                    has_key: false,
                    storage: KeyStorage::None
                },
                KeyState {
                    provider: LiveProvider::Openai,
                    has_key: false,
                    storage: KeyStorage::None
                },
            ]
        );
        assert_eq!(counting.gets(), 0, "status must not read a key");
    }

    #[test]
    fn status_after_a_key_is_saved_never_contains_it() {
        let counting = Counting::new();
        let live = LiveState::new(counting.clone());
        set_key(&live, LiveProvider::Openai, format!("  {SECRET}\n")).unwrap();
        let st = status(&live, &on());
        assert!(st.enabled && st.consent_current);
        let openai = st.keys[1];
        assert!(openai.has_key);
        assert_eq!(openai.storage, KeyStorage::Session);
        assert!(!st.keys[0].has_key);
        let json = serde_json::to_string(&st).unwrap();
        assert!(!json.contains(SECRET) && !json.contains("AIza"));
        assert_eq!(counting.gets(), 0);
        let wire = serde_json::to_value(&st).unwrap();
        assert_eq!(wire["keys"][1]["storage"], "session");
        assert_eq!(wire["provider"], "gemini");
    }

    #[test]
    fn status_reflects_the_keychain_and_openai_preference() {
        let live = LiveState::new(Arc::new(MemoryStore::pretending_to_be_a_keychain()));
        set_key(&live, LiveProvider::Gemini, SECRET.into()).unwrap();
        let prefs = Preferences {
            live_provider: "openai".into(),
            live_max_minutes: 7,
            ..Preferences::default()
        };
        let st = status(&live, &prefs);
        assert!(st.keychain_available);
        assert_eq!(st.keys[0].storage, KeyStorage::Keychain);
        assert_eq!(st.provider, LiveProvider::Openai);
        assert_eq!(st.max_minutes, 7);
    }

    // ---- keys ----------------------------------------------------------------

    #[test]
    fn set_and_clear_key_round_trip_and_trim() {
        let live = LiveState::new(Arc::new(MemoryStore::new()));
        set_key(&live, LiveProvider::Gemini, format!(" {SECRET} ")).unwrap();
        assert_eq!(
            live.keys
                .get(LiveProvider::Gemini)
                .unwrap()
                .unwrap()
                .expose(),
            SECRET
        );
        clear_key(&live, LiveProvider::Gemini).unwrap();
        assert!(live.keys.get(LiveProvider::Gemini).unwrap().is_none());
        clear_key(&live, LiveProvider::Gemini).unwrap();
    }

    #[test]
    fn a_bad_key_is_refused_without_echoing_it() {
        let live = LiveState::new(Arc::new(MemoryStore::new()));
        for bad in [
            "",
            "   ",
            "has space inside",
            "line\nbreak",
            "tab\there",
            "accént",
            &"k".repeat(MAX_KEY_CHARS + 1),
        ] {
            let err = set_key(&live, LiveProvider::Gemini, bad.to_string()).unwrap_err();
            if !bad.trim().is_empty() {
                assert!(!err.contains(bad), "{err}");
            }
            assert!(live.keys.get(LiveProvider::Gemini).unwrap().is_none());
        }
    }

    // ---- start gates ----------------------------------------------------------

    async fn refused(prefs: &Preferences, live: &Arc<LiveState>) -> String {
        let (events, emit) = sink();
        let err = start(
            live,
            prefs,
            LiveProvider::Gemini,
            LiveScenario::Conversation,
            emit,
            None, // the real endpoint: a refusal must never get as far as using it
        )
        .await
        .unwrap_err();
        assert!(events.lock().unwrap().is_empty(), "no event on a refusal");
        err
    }

    #[tokio::test]
    async fn disabled_is_refused_before_the_key_store_is_touched() {
        let counting = Counting::new();
        counting
            .set(LiveProvider::Gemini, &ApiKey::new(SECRET.into()))
            .unwrap();
        let live = Arc::new(LiveState::new(counting.clone()));
        let prefs = Preferences {
            live_enabled: false,
            live_consented_version: LIVE_CONSENT_VERSION,
            ..Preferences::default()
        };
        let err = refused(&prefs, &live).await;
        assert!(err.starts_with("LIVE_DISABLED:"), "{err}");
        assert_eq!(counting.gets(), 0, "no key read when disabled");
        assert!(active_id(&live).is_none());
        assert!(!live.busy.load(Ordering::SeqCst), "the claim is released");
    }

    #[tokio::test]
    async fn consent_is_required_and_is_checked_after_enabled() {
        let counting = Counting::new();
        let live = Arc::new(LiveState::new(counting.clone()));
        let prefs = Preferences {
            live_enabled: true,
            live_consented_version: 0,
            ..Preferences::default()
        };
        let err = refused(&prefs, &live).await;
        assert!(err.starts_with("LIVE_CONSENT_REQUIRED:"), "{err}");
        // Neither off nor unconsented: disabled wins.
        let both = Preferences::default();
        assert!(refused(&both, &live).await.starts_with("LIVE_DISABLED:"));
        assert_eq!(counting.gets(), 0, "no key read without consent");
    }

    #[tokio::test]
    async fn no_key_is_refused_last() {
        let live = Arc::new(LiveState::new(Arc::new(MemoryStore::new())));
        let err = refused(&on(), &live).await;
        assert!(err.starts_with("LIVE_NO_KEY:"), "{err}");
        assert!(!live.busy.load(Ordering::SeqCst));
        // A key for the other provider does not count.
        live.keys
            .set(LiveProvider::Openai, &ApiKey::new(SECRET.into()))
            .unwrap();
        assert!(refused(&on(), &live).await.starts_with("LIVE_NO_KEY:"));
    }

    #[tokio::test]
    async fn busy_is_refused_before_no_key_and_after_consent() {
        let live = Arc::new(LiveState::new(Arc::new(MemoryStore::new())));
        // A start already in flight.
        live.busy.store(true, Ordering::SeqCst);
        assert!(refused(&on(), &live).await.starts_with("LIVE_BUSY:"));
        assert!(
            live.busy.load(Ordering::SeqCst),
            "a refused start must not release another start's claim"
        );
        // Consent still comes first.
        assert!(refused(&Preferences::default(), &live)
            .await
            .starts_with("LIVE_DISABLED:"));
    }

    // ---- full sessions against the local server ------------------------------

    #[tokio::test]
    async fn a_session_starts_runs_one_at_a_time_and_stops() {
        let live = state_with_key(LiveProvider::Gemini);
        let (addr, mut frames) = spawn_server().await;
        let (events, emit) = sink();
        let started = start(
            &live,
            &on(),
            LiveProvider::Gemini,
            LiveScenario::Interview,
            emit,
            Some(opts(addr)),
        )
        .await
        .unwrap();
        assert_eq!(started.input_sample_rate, 16_000);
        assert_eq!(started.output_sample_rate, 24_000);
        assert_eq!(
            active_id(&live).as_deref(),
            Some(started.session_id.as_str())
        );
        assert!(status(&live, &on()).active);
        assert!(
            !live.busy.load(Ordering::SeqCst),
            "the start claim is released"
        );

        // The setup the provider saw used the model from preferences.
        let setup = frames.recv().await.unwrap();
        assert!(
            setup.contains(&crate::prefs::DEFAULT_LIVE_MODEL.to_string()),
            "{setup}"
        );

        // One at a time.
        let (_e2, emit2) = sink();
        let err = start(
            &live,
            &on(),
            LiveProvider::Gemini,
            LiveScenario::Conversation,
            emit2,
            Some(opts(addr)),
        )
        .await
        .unwrap_err();
        assert!(err.starts_with("LIVE_BUSY:"), "{err}");

        // Audio reaches the socket; the wrong id is refused.
        send_audio(&live, Some(&started.session_id), &[0, 1, 2, 3]).unwrap();
        let audio = frames.recv().await.unwrap();
        assert!(audio.contains("realtimeInput"), "{audio}");
        assert!(send_audio(&live, Some("other"), &[0, 0])
            .unwrap_err()
            .starts_with("LIVE_NO_SESSION:"));
        assert!(send_audio(&live, None, &[0, 0])
            .unwrap_err()
            .starts_with("LIVE_NO_SESSION:"));
        interrupt(&live, &started.session_id).await.unwrap();
        assert!(interrupt(&live, "other")
            .await
            .unwrap_err()
            .starts_with("LIVE_NO_SESSION:"));
        assert!(stop(&live, "other")
            .await
            .unwrap_err()
            .starts_with("LIVE_NO_SESSION:"));

        stop(&live, &started.session_id).await.unwrap();
        wait_for(&events, |e| {
            e.contains(&LiveEvent::Ended {
                reason: LiveEndReason::User,
            })
        })
        .await;
        wait_idle(&live).await;
        assert!(!status(&live, &on()).active);
        assert!(send_audio(&live, Some(&started.session_id), &[0, 0]).is_err());

        // The key never reached an event.
        let json = serde_json::to_string(&*events.lock().unwrap()).unwrap();
        assert!(!json.contains(SECRET));
    }

    #[tokio::test]
    async fn turning_live_off_ends_the_session_as_disabled() {
        let live = state_with_key(LiveProvider::Gemini);
        let (addr, _frames) = spawn_server().await;
        let (events, emit) = sink();
        let started = start(
            &live,
            &on(),
            LiveProvider::Gemini,
            LiveScenario::Conversation,
            emit,
            Some(opts(addr)),
        )
        .await
        .unwrap();

        // Still allowed: nothing happens.
        assert!(!stop_if_not_allowed(&live, &on()));
        assert!(active_id(&live).is_some());

        let off = Preferences {
            live_enabled: false,
            ..on()
        };
        assert!(stop_if_not_allowed(&live, &off));
        wait_for(&events, |e| {
            e.contains(&LiveEvent::Ended {
                reason: LiveEndReason::Disabled,
            })
        })
        .await;
        assert!(send_audio(&live, Some(&started.session_id), &[0, 0]).is_err());
        assert!(!stop_if_not_allowed(&live, &off), "nothing left to stop");
    }

    #[tokio::test]
    async fn withdrawn_consent_ends_the_session_too() {
        let live = state_with_key(LiveProvider::Gemini);
        let (addr, _frames) = spawn_server().await;
        let (events, emit) = sink();
        start(
            &live,
            &on(),
            LiveProvider::Gemini,
            LiveScenario::Conversation,
            emit,
            Some(opts(addr)),
        )
        .await
        .unwrap();
        let unconsented = Preferences {
            live_consented_version: 0,
            ..on()
        };
        assert!(stop_if_not_allowed(&live, &unconsented));
        wait_for(&events, |e| {
            e.iter().any(|x| {
                matches!(
                    x,
                    LiveEvent::Ended {
                        reason: LiveEndReason::Disabled
                    }
                )
            })
        })
        .await;
    }

    #[tokio::test]
    async fn a_failed_start_reports_the_code_and_frees_the_slot() {
        let live = state_with_key(LiveProvider::Gemini);
        // Nothing listens here: connection refused.
        let addr = {
            let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
            l.local_addr().unwrap()
        };
        let (events, emit) = sink();
        let err = start(
            &live,
            &on(),
            LiveProvider::Gemini,
            LiveScenario::Conversation,
            emit,
            Some(opts(addr)),
        )
        .await
        .unwrap_err();
        assert_eq!(err, "LIVE_PROVIDER: no_network");
        assert!(!err.contains(SECRET));
        assert!(active_id(&live).is_none());
        assert!(!live.busy.load(Ordering::SeqCst));
        // The webview also hears it through the channel.
        let evs = events.lock().unwrap().clone();
        assert!(evs.iter().any(|e| matches!(
            e,
            LiveEvent::Ended {
                reason: LiveEndReason::Error
            }
        )));
        // And may start again at once.
        drop(evs);
        let (addr2, _f) = spawn_server().await;
        let (_e, emit2) = sink();
        let again = start(
            &live,
            &on(),
            LiveProvider::Gemini,
            LiveScenario::Conversation,
            emit2,
            Some(opts(addr2)),
        )
        .await;
        assert!(again.is_ok(), "{again:?}");
    }

    #[tokio::test]
    async fn the_openai_session_reports_its_input_rate() {
        // Rates only; the OpenAI wire flow is covered in live.rs. Refused by a
        // dead endpoint, but the gate order and rates are provider-specific.
        assert_eq!(LiveProvider::Openai.input_sample_rate(), 24_000);
        let live = Arc::new(LiveState::new(Arc::new(MemoryStore::new())));
        let (_e, emit) = sink();
        let err = start(
            &live,
            &on(),
            LiveProvider::Openai,
            LiveScenario::Conversation,
            emit,
            None,
        )
        .await
        .unwrap_err();
        assert!(err.starts_with("LIVE_NO_KEY:"), "{err}");
    }

    // ---- audio queue --------------------------------------------------------

    fn parked_session(live: &LiveState, id: &str, cap: usize) -> mpsc::Receiver<SessionIn> {
        let (tx, rx) = mpsc::channel(cap);
        *live.active.lock().unwrap() = Some(ActiveSession {
            id: id.into(),
            tx,
            disabled: Arc::new(AtomicBool::new(false)),
        });
        rx
    }

    #[test]
    fn audio_frames_are_dropped_when_the_queue_is_full_and_never_pile_up() {
        let live = LiveState::new(Arc::new(MemoryStore::new()));
        let mut rx = parked_session(&live, "s1", 2);
        for _ in 0..10 {
            send_audio(&live, Some("s1"), &[1, 2]).unwrap();
        }
        let mut queued = 0;
        while rx.try_recv().is_ok() {
            queued += 1;
        }
        assert_eq!(queued, 2, "only the queue's capacity is held");
    }

    #[test]
    fn oversized_audio_is_refused() {
        let live = LiveState::new(Arc::new(MemoryStore::new()));
        let _rx = parked_session(&live, "s1", 2);
        assert!(send_audio(&live, Some("s1"), &vec![0; MAX_AUDIO_BYTES + 1]).is_err());
        assert!(send_audio(&live, Some("s1"), &vec![0; MAX_AUDIO_BYTES]).is_ok());
    }

    #[test]
    fn audio_to_a_session_that_has_gone_is_no_session() {
        let live = LiveState::new(Arc::new(MemoryStore::new()));
        drop(parked_session(&live, "s1", 2)); // receiver gone
        let err = send_audio(&live, Some("s1"), &[0, 0]).unwrap_err();
        assert!(err.starts_with("LIVE_NO_SESSION:"), "{err}");
    }

    #[tokio::test]
    async fn stop_and_interrupt_give_up_if_the_queue_stays_full() {
        let live = LiveState::new(Arc::new(MemoryStore::new()));
        let _rx = parked_session(&live, "s1", 1);
        send_audio(&live, Some("s1"), &[0, 0]).unwrap(); // fills it
        let err = stop(&live, "s1").await.unwrap_err();
        assert!(err.starts_with("LIVE_NO_SESSION:"), "{err}");
    }

    // ---- live_test_key ------------------------------------------------------

    /// One-shot HTTP/1.1 server that answers with `status` and reports the
    /// request head it saw.
    async fn http_server(status: u16) -> (String, oneshot::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = oneshot::channel();
        tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 4096];
            let n = s.read(&mut buf).await.unwrap();
            let _ = tx.send(String::from_utf8_lossy(&buf[..n]).to_string());
            let body = "{}";
            let resp = format!(
                "HTTP/1.1 {status} X\r\ncontent-length: {}\r\ncontent-type: application/json\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            s.write_all(resp.as_bytes()).await.unwrap();
        });
        (format!("http://{addr}/v1/models"), rx)
    }

    #[tokio::test]
    async fn the_key_test_maps_statuses_and_keeps_the_key_out_of_the_url() {
        let key = ApiKey::new(SECRET.into());
        for (status, ok, code) in [
            (200, true, None),
            (401, false, Some(LiveErrorCode::Auth)),
            (400, false, Some(LiveErrorCode::Auth)),
            (403, false, Some(LiveErrorCode::Forbidden)),
            (429, false, Some(LiveErrorCode::Quota)),
            (500, false, Some(LiveErrorCode::Provider)),
        ] {
            let (url, head) = http_server(status).await;
            let r = test_key_at(LiveProvider::Gemini, &key, &url, Duration::from_secs(2)).await;
            assert_eq!((r.ok, r.code), (ok, code), "status {status}");
            let head = head.await.unwrap();
            let request_line = head.lines().next().unwrap();
            assert!(!request_line.contains(SECRET), "{request_line}");
            assert!(head.to_ascii_lowercase().contains("x-goog-api-key"));
        }
        let (url, head) = http_server(200).await;
        let r = test_key_at(LiveProvider::Openai, &key, &url, Duration::from_secs(2)).await;
        assert!(r.ok);
        let head = head.await.unwrap().to_ascii_lowercase();
        assert!(head.contains(&format!(
            "authorization: bearer {}",
            SECRET.to_ascii_lowercase()
        )));
    }

    #[tokio::test]
    async fn the_key_test_does_not_follow_redirects_and_maps_failures() {
        let key = ApiKey::new(SECRET.into());
        let (url, _head) = http_server(302).await;
        let r = test_key_at(LiveProvider::Gemini, &key, &url, Duration::from_secs(2)).await;
        assert!(!r.ok);

        let dead = {
            let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
            format!("http://{}/", l.local_addr().unwrap())
        };
        let r = test_key_at(LiveProvider::Gemini, &key, &dead, Duration::from_secs(2)).await;
        assert_eq!(r.code, Some(LiveErrorCode::NoNetwork));

        // A server that accepts and never answers hits the timeout.
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", l.local_addr().unwrap());
        tokio::spawn(async move {
            let (_s, _) = l.accept().await.unwrap();
            tokio::time::sleep(Duration::from_secs(5)).await;
        });
        let r = test_key_at(LiveProvider::Gemini, &key, &url, Duration::from_millis(200)).await;
        assert_eq!(r.code, Some(LiveErrorCode::Timeout));
    }

    #[tokio::test]
    async fn the_key_test_is_gated_and_reads_no_key_when_refused() {
        let counting = Counting::new();
        counting
            .set(LiveProvider::Gemini, &ApiKey::new(SECRET.into()))
            .unwrap();
        let live = LiveState::new(counting.clone());
        let err = test_key(&live, &Preferences::default(), LiveProvider::Gemini)
            .await
            .unwrap_err();
        assert!(err.starts_with("LIVE_DISABLED:"), "{err}");
        let no_consent = Preferences {
            live_enabled: true,
            ..Preferences::default()
        };
        let err = test_key(&live, &no_consent, LiveProvider::Gemini)
            .await
            .unwrap_err();
        assert!(err.starts_with("LIVE_CONSENT_REQUIRED:"), "{err}");
        assert_eq!(counting.gets(), 0);
        let err = test_key(&live, &on(), LiveProvider::Openai)
            .await
            .unwrap_err();
        assert!(err.starts_with("LIVE_NO_KEY:"), "{err}");
    }

    // ---- a key never leaves the key store -----------------------------------

    /// The key is saved, live is fully set up, and then every place the key
    /// must never be is searched for it: the settings table, the preferences
    /// the webview gets, a database backup, the diagnostics report, the status
    /// and the events of a session that used it.
    #[tokio::test]
    async fn a_saved_key_never_appears_in_prefs_backups_diagnostics_or_status() {
        let dir = std::env::temp_dir().join(format!(
            "olp-live-keys-test-{}-{}",
            std::process::id(),
            crate::db::now_unix()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect(&format!(
                "sqlite://{}?mode=rwc",
                dir.join("app.db").display()
            ))
            .await
            .unwrap();
        crate::db::testing::apply_range(&pool, 1..=7).await;

        let live = state_with_key(LiveProvider::Gemini);
        let (addr, _frames) = spawn_server().await;
        let (events, emit) = sink();
        let started = start(
            &live,
            &on(),
            LiveProvider::Gemini,
            LiveScenario::Conversation,
            emit,
            Some(opts(addr)),
        )
        .await
        .unwrap();
        send_audio(&live, Some(&started.session_id), &[0, 0]).unwrap();
        stop(&live, &started.session_id).await.unwrap();
        wait_idle(&live).await;

        let saved = crate::prefs::save(&pool, &on()).await.unwrap();
        let backup = dir.join("backup.db");
        crate::backup::backup_to(&pool, &backup).await.unwrap();
        let rows: Vec<(String, String)> = sqlx::query_as("SELECT key, value FROM app_settings")
            .fetch_all(&pool)
            .await
            .unwrap();
        let snapshot = crate::diagnostics::Snapshot {
            version: "0.0.0",
            os: "linux",
            arch: "x86_64",
            bundle: None,
            asr_model: false,
            asr_vocab: false,
            tts_voice: false,
            ep_report: "CPU",
            prefs: &saved,
            cards: 0,
            decks: 0,
            reviews: 0,
            attempts: 0,
            custom_prompts: 0,
        };
        let outputs = [
            ("app_settings", format!("{rows:?}")),
            ("preferences", serde_json::to_string(&saved).unwrap()),
            ("preferences debug", format!("{saved:?}")),
            ("diagnostics", crate::diagnostics::render(&snapshot)),
            (
                "status",
                serde_json::to_string(&status(&live, &saved)).unwrap(),
            ),
            (
                "session events",
                serde_json::to_string(&*events.lock().unwrap()).unwrap(),
            ),
            (
                "backup file",
                String::from_utf8_lossy(&std::fs::read(&backup).unwrap()).to_string(),
            ),
        ];
        for (what, text) in outputs {
            assert!(!text.contains(SECRET), "the key leaked into {what}");
        }
        // The key is still where it belongs.
        assert_eq!(
            live.keys
                .get(LiveProvider::Gemini)
                .unwrap()
                .unwrap()
                .expose(),
            SECRET
        );
        pool.close().await;
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ---- wire shapes --------------------------------------------------------

    #[test]
    fn started_and_key_test_wire_shapes() {
        let s = LiveStarted {
            session_id: "abc".into(),
            input_sample_rate: 16_000,
            output_sample_rate: 24_000,
        };
        assert_eq!(
            serde_json::to_value(&s).unwrap(),
            serde_json::json!({"session_id":"abc","input_sample_rate":16000,"output_sample_rate":24000})
        );
        assert_eq!(
            serde_json::to_value(LiveKeyTest {
                ok: false,
                code: Some(LiveErrorCode::NoNetwork)
            })
            .unwrap(),
            serde_json::json!({"ok":false,"code":"no_network"})
        );
        assert_eq!(
            serde_json::to_value(LiveKeyTest {
                ok: true,
                code: None
            })
            .unwrap(),
            serde_json::json!({"ok":true,"code":null})
        );
    }

    #[test]
    fn the_status_wire_shape_matches_the_contract() {
        let live = LiveState::new(Arc::new(MemoryStore::new()));
        let v = serde_json::to_value(status(&live, &Preferences::default())).unwrap();
        let mut names: Vec<_> = v.as_object().unwrap().keys().cloned().collect();
        names.sort();
        assert_eq!(
            names,
            [
                "active",
                "consent_current",
                "consented_version",
                "enabled",
                "keychain_available",
                "keys",
                "max_minutes",
                "model",
                "provider"
            ]
        );
        assert_eq!(
            v["keys"][0],
            serde_json::json!({"provider":"gemini","has_key":false,"storage":"none"})
        );
    }
}
