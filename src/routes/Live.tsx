import { useCallback, useEffect, useState } from "preact/hooks";

import { interruptLive, saveLiveConsent, startLive, stopLive } from "../app/liveSession";
import {
  liveActive,
  liveCapMinutes,
  liveError,
  liveNotice,
  liveProviderInUse,
  liveStartedAt,
  liveStarting,
  liveSummary,
  liveTranscript,
  liveUsage,
  type LiveSummary,
} from "../app/liveState";
import { navigate } from "../app/router";
import { LiveConsent } from "../components/LiveConsent";
import { ipc } from "../ipc/commands";
import type { LiveProvider, LiveScenario, LiveStatus } from "../ipc/types";
import {
  LIVE_CONSENT_VERSION,
  LIVE_NOT_SCORED,
  LIVE_SCENARIOS,
  RATES_LAST_CHECKED,
  estimateLiveCost,
  formatClock,
  formatEstimate,
  friendlyLiveError,
  liveEndMessage,
  providerLabel,
} from "../lib/live";

/** The cost line. Always called an estimate, and absent before the provider reports usage. */
function costLine(
  provider: LiveProvider,
  usage: { input: number | null; output: number | null },
  ended = false,
): string {
  const usd = estimateLiveCost(provider, usage);
  if (usd === null) {
    return ended
      ? "Cost estimate: the provider reported no usage for this session."
      : "Cost estimate: appears once the provider reports usage.";
  }
  return `Cost estimate: ${formatEstimate(usd)}. This is a rough estimate from the usage the provider reports, at list rates last checked ${RATES_LAST_CHECKED}. Your provider's bill is the real figure.`;
}

export function Live() {
  const [status, setStatus] = useState<LiveStatus | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [scenario, setScenario] = useState<LiveScenario>("conversation");
  const [now, setNow] = useState(() => Date.now());
  const [savingConsent, setSavingConsent] = useState(false);

  const active = liveActive.value;
  const starting = liveStarting.value;
  const startedAt = liveStartedAt.value;
  const turns = liveTranscript.value;
  const summary = liveSummary.value;

  const loadStatus = useCallback(async () => {
    try {
      setStatus(await ipc().liveStatus());
      setLoadError(null);
    } catch (e) {
      setLoadError(friendlyLiveError(e));
    }
  }, []);

  useEffect(() => {
    void loadStatus();
  }, [loadStatus]);

  // The clock only ticks while a session runs.
  useEffect(() => {
    if (!active) return;
    setNow(Date.now());
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [active]);

  const acceptConsent = async () => {
    setSavingConsent(true);
    try {
      await saveLiveConsent(LIVE_CONSENT_VERSION);
      await loadStatus();
    } catch (e) {
      setLoadError(friendlyLiveError(e));
    } finally {
      setSavingConsent(false);
    }
  };

  const error = liveError.value ?? loadError;
  const keyState = status?.keys.find((k) => k.provider === status.provider);

  let body;
  if (active) {
    body = (
      <div class="live-session">
        <p>
          Time {formatClock(startedAt === null ? 0 : now - startedAt)} of{" "}
          {formatClock(liveCapMinutes.value * 60_000)}
        </p>
        <p class="muted">{costLine(liveProviderInUse.value, liveUsage.value)}</p>
        <div class="row">
          <button type="button" onClick={() => void interruptLive()}>
            Interrupt reply
          </button>
          <button type="button" class="primary" onClick={() => void stopLive()}>
            End session
          </button>
        </div>
      </div>
    );
  } else if (!status) {
    body = loadError ? null : <p class="muted">Loading…</p>;
  } else if (!status.enabled) {
    body = (
      <div>
        <p>Live conversation is turned off.</p>
        <div class="row">
          <button type="button" onClick={() => navigate("settings")}>
            Open Settings
          </button>
        </div>
      </div>
    );
  } else if (!status.consent_current) {
    body = <LiveConsent accepted={false} level={2} disabled={savingConsent} onAccept={() => void acceptConsent()} />;
  } else if (!keyState?.has_key) {
    body = (
      <div>
        <p>Add your {providerLabel(status.provider)} API key in Settings before you start.</p>
        <div class="row">
          <button type="button" onClick={() => navigate("settings")}>
            Open Settings
          </button>
        </div>
      </div>
    );
  } else {
    body = (
      <div>
        <div class="row" role="radiogroup" aria-label="Scenario">
          {LIVE_SCENARIOS.map((s) => (
            <label key={s.id} class="live-scenario">
              <input
                type="radio"
                name="live-scenario"
                checked={scenario === s.id}
                onChange={() => setScenario(s.id)}
              />
              <span>
                {s.label}
                <span class="muted"> {s.detail}</span>
              </span>
            </label>
          ))}
        </div>
        <p class="muted">
          Using {providerLabel(status.provider)}, model {status.model}. Sessions end after{" "}
          {status.max_minutes} minutes.
        </p>
        <div class="row">
          <button
            type="button"
            class="primary"
            disabled={starting}
            onClick={() => void startLive(scenario)}
          >
            {starting ? "Starting…" : "Start session"}
          </button>
        </div>
      </div>
    );
  }

  return (
    <section class="route route-wide">
      <h1 tabIndex={-1}>Live conversation</h1>
      <p class="muted">{LIVE_NOT_SCORED}</p>

      {error && (
        <p class="notice notice-error" role="alert">
          {error}
        </p>
      )}
      {liveNotice.value && active && <p class="notice">{liveNotice.value}</p>}

      {body}

      {summary && !active && <SessionSummary summary={summary} />}

      {(active || turns.length > 0) && (
        <section class="live-transcript-section">
          <h2>Transcript</h2>
          {turns.length === 0 ? (
            <p class="muted">Start speaking. What you and your partner say appears here.</p>
          ) : (
            <ol class="live-transcript" aria-label="Transcript">
              {turns.map((t) => (
                <li key={t.id} class={`live-turn live-turn-${t.role}`}>
                  <strong>{t.role === "user" ? "You" : "Partner"}</strong> {t.text}
                </li>
              ))}
            </ol>
          )}
        </section>
      )}
    </section>
  );
}

function SessionSummary(props: { summary: LiveSummary }) {
  const { summary } = props;
  return (
    <section class="live-summary">
      <h2>Session summary</h2>
      <p>{liveEndMessage(summary.reason)}</p>
      <dl class="live-facts">
        <dt>Length</dt>
        <dd>{formatClock(summary.durationMs)}</dd>
        <dt>Your turns</dt>
        <dd>{summary.yourTurns}</dd>
        <dt>Replies</dt>
        <dd>{summary.replies}</dd>
      </dl>
      <p class="muted">{costLine(summary.provider, summary.usage, true)}</p>
    </section>
  );
}
