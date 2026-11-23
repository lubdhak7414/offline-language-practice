import { useCallback, useEffect, useRef, useState } from "preact/hooks";

import { ipc } from "../ipc/commands";
import type { KeyState, LiveProvider, LiveStatus, Preferences } from "../ipc/types";
import {
  LIVE_CONSENT_VERSION,
  LIVE_PROVIDERS,
  LIVE_SPEND_NOTE,
  friendlyLiveError,
  isValidLiveModel,
  liveCodeMessage,
  providerLabel,
} from "../lib/live";
import { LiveConsent } from "./LiveConsent";
import { NumberSetting } from "./NumberSetting";

const MODEL_RULE = "Use letters, digits, dots, dashes and underscores, up to 64 characters.";

/** What the key store holds, in words. Never the key, never part of it. */
function keyLine(key: KeyState | undefined): string {
  if (!key || !key.has_key) return "No key";
  return key.storage === "keychain"
    ? "Key saved in your system keychain"
    : "Key kept for this session only, because no keychain is available";
}

/**
 * Settings, "Live conversation (online)".
 *
 * Off by default. Nothing here reads a key or opens a connection: the status
 * line comes from `live_status` (key-storage state only), and "Test key" is
 * the only call that reaches a provider, and only when clicked.
 */
export function LiveSettings(props: {
  prefs: Preferences;
  savePrefs: (next: Preferences) => Promise<void>;
}) {
  const { prefs, savePrefs } = props;
  const enabled = prefs.live_enabled;
  const [status, setStatus] = useState<LiveStatus | null>(null);
  const [drafts, setDrafts] = useState<Record<LiveProvider, string>>({ gemini: "", openai: "" });
  const [testing, setTesting] = useState<LiveProvider | null>(null);
  const [testResult, setTestResult] = useState<{ provider: LiveProvider; ok: boolean; text: string } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [modelDraft, setModelDraft] = useState(prefs.live_model);
  const [modelError, setModelError] = useState<string | null>(null);
  const busy = useRef(false);

  useEffect(() => setModelDraft(prefs.live_model), [prefs.live_model]);

  // Key-storage state only; no key is read and no socket opens.
  useEffect(() => {
    if (!enabled) {
      setStatus(null);
      return;
    }
    let alive = true;
    ipc()
      .liveStatus()
      .then((s) => {
        if (alive) setStatus(s);
      })
      .catch((e) => {
        if (alive) setError(friendlyLiveError(e));
      });
    return () => {
      alive = false;
    };
  }, [enabled]);

  const saveKey = useCallback(async (provider: LiveProvider, key: string) => {
    if (busy.current || key.trim() === "") return;
    busy.current = true;
    setError(null);
    setTestResult(null);
    try {
      setStatus(await ipc().liveSetKey(provider, key.trim()));
      // The key lives in the backend now; do not leave it in the page.
      setDrafts((d) => ({ ...d, [provider]: "" }));
    } catch (e) {
      setError(friendlyLiveError(e));
    } finally {
      busy.current = false;
    }
  }, []);

  const removeKey = useCallback(async (provider: LiveProvider) => {
    if (busy.current) return;
    busy.current = true;
    setError(null);
    setTestResult(null);
    try {
      setStatus(await ipc().liveClearKey(provider));
    } catch (e) {
      setError(friendlyLiveError(e));
    } finally {
      busy.current = false;
    }
  }, []);

  const testKey = useCallback(async (provider: LiveProvider) => {
    if (busy.current) return;
    busy.current = true;
    setError(null);
    setTestResult(null);
    setTesting(provider);
    try {
      const r = await ipc().liveTestKey(provider);
      setTestResult({
        provider,
        ok: r.ok,
        text: r.ok
          ? `${providerLabel(provider)} accepted this key.`
          : liveCodeMessage(r.code ?? "unknown"),
      });
    } catch (e) {
      setError(friendlyLiveError(e));
    } finally {
      busy.current = false;
      setTesting(null);
    }
  }, []);

  const changeProvider = (id: string) => {
    // A model id belongs to one provider: moving to the other one while the
    // field still holds the first one's default would fail at the first start.
    const from = LIVE_PROVIDERS.find((p) => p.id === prefs.live_provider);
    const to = LIVE_PROVIDERS.find((p) => p.id === id);
    const model = to && from && prefs.live_model === from.defaultModel ? to.defaultModel : prefs.live_model;
    void savePrefs({ ...prefs, live_provider: id, live_model: model });
  };

  const commitModel = (raw: string) => {
    const next = raw.trim();
    if (!isValidLiveModel(next)) {
      setModelError(MODEL_RULE);
      setModelDraft(prefs.live_model);
      return;
    }
    setModelError(null);
    if (next !== prefs.live_model) void savePrefs({ ...prefs, live_model: next });
  };

  const consentCurrent = prefs.live_consented_version >= LIVE_CONSENT_VERSION;
  const keyFor = (p: LiveProvider) => status?.keys.find((k) => k.provider === p);

  return (
    <section class="settings-section">
      <h2>Live conversation (online)</h2>
      <p>
        Talk with a cloud speech partner using your own API key. This is off unless you turn it
        on, and nothing is sent anywhere until you start a session.
      </p>
      <div class="row">
        <label>
          <input
            type="checkbox"
            checked={enabled}
            onChange={(e) =>
              void savePrefs({ ...prefs, live_enabled: (e.target as HTMLInputElement).checked })
            }
          />
          Turn on live conversation
        </label>
      </div>

      {enabled && (
        <>
          <LiveConsent
            accepted={consentCurrent}
            level={3}
            onAccept={() => void savePrefs({ ...prefs, live_consented_version: LIVE_CONSENT_VERSION })}
            onWithdraw={() => void savePrefs({ ...prefs, live_consented_version: 0 })}
          />

          {error && (
            <p class="notice notice-error" role="alert">
              {error}
            </p>
          )}

          <div class="row">
            <label for="setting-live-provider">Provider</label>
            <select
              id="setting-live-provider"
              value={prefs.live_provider}
              onChange={(e) => changeProvider((e.target as HTMLSelectElement).value)}
            >
              {LIVE_PROVIDERS.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.label}
                </option>
              ))}
            </select>
          </div>
          <div class="row">
            <label for="setting-live-model">Model</label>
            <input
              id="setting-live-model"
              type="text"
              maxLength={64}
              spellcheck={false}
              autocomplete="off"
              value={modelDraft}
              aria-describedby={modelError ? "setting-live-model-error" : undefined}
              aria-invalid={modelError ? true : undefined}
              onInput={(e) => setModelDraft((e.target as HTMLInputElement).value)}
              onChange={(e) => commitModel((e.target as HTMLInputElement).value)}
            />
          </div>
          {modelError && (
            <p class="muted error" id="setting-live-model-error">
              {modelError}
            </p>
          )}
          <div class="row">
            <label for="setting-live-minutes">Longest session (minutes, 1 to 30)</label>
            <NumberSetting
              id="setting-live-minutes"
              min={1}
              max={30}
              value={prefs.live_max_minutes}
              onCommit={(n) => void savePrefs({ ...prefs, live_max_minutes: n })}
            />
          </div>
          <p class="muted">{LIVE_SPEND_NOTE}</p>

          {LIVE_PROVIDERS.map((p) => {
            const state = keyFor(p.id);
            const draft = drafts[p.id];
            return (
              <div key={p.id} class="live-key">
                <div class="row">
                  <label for={`setting-live-key-${p.id}`}>{p.label} API key</label>
                  <input
                    id={`setting-live-key-${p.id}`}
                    type="password"
                    autocomplete="off"
                    spellcheck={false}
                    value={draft}
                    onInput={(e) => {
                      const value = (e.target as HTMLInputElement).value;
                      setDrafts((d) => ({ ...d, [p.id]: value }));
                    }}
                  />
                  <button
                    type="button"
                    disabled={draft.trim() === ""}
                    onClick={() => void saveKey(p.id, draft)}
                  >
                    Save key
                  </button>
                  <button type="button" disabled={!state?.has_key} onClick={() => void removeKey(p.id)}>
                    Remove key
                  </button>
                  <button
                    type="button"
                    disabled={!state?.has_key || !consentCurrent || testing !== null}
                    onClick={() => void testKey(p.id)}
                  >
                    Test key
                  </button>
                </div>
                <p class="muted">
                  {status ? keyLine(state) : "Checking…"}
                  {testing === p.id && " Testing with one request to the provider…"}
                </p>
                {testResult && testResult.provider === p.id && (
                  <p class={testResult.ok ? undefined : "muted error"}>{testResult.text}</p>
                )}
              </div>
            );
          })}
          <p class="muted">
            Test key makes one request to the provider to check the key. Nothing else here contacts
            a provider.
          </p>
        </>
      )}
    </section>
  );
}
