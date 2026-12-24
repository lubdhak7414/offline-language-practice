import { ipc } from "../ipc/commands";
import type { LiveEndReason, LiveEvent, LiveProvider, LiveScenario, Preferences } from "../ipc/types";
import { friendlyMicError } from "../lib/errors";
import { friendlyLiveError, hasLivePrefix, liveCodeMessage, liveEndMessage } from "../lib/live";
import { applyLiveText, closeLiveTurns } from "../lib/liveTranscript";
import { liveAudio, type LiveCapture, type LivePlayer } from "./liveAudio";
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
  resetLiveState,
} from "./liveState";

/**
 * The one live session, owned outside any route.
 *
 * The banner and the Live screen both read signals; this module is the only
 * writer. It outlives the Live route on purpose: a learner who navigates away
 * mid-session must still see the banner and be able to stop, so the session
 * cannot belong to a component that unmounts.
 */

type Run = {
  id: string | null;
  provider: LiveProvider;
  player: LivePlayer | null;
  capture: LiveCapture | null;
  startedAt: number;
  finished: boolean;
  /** Reply audio is still arriving. */
  replying: boolean;
  /** The reply was interrupted: drop what else arrives of it. */
  muted: boolean;
};

let run: Run | null = null;
let announcer: (msg: string) => void = () => {};

/** App registers the toast channel here; returns the unregister function. */
export function setLiveAnnouncer(fn: (msg: string) => void): () => void {
  announcer = fn;
  return () => {
    if (announcer === fn) announcer = () => {};
  };
}

function isProvider(s: string): s is LiveProvider {
  return s === "gemini" || s === "openai";
}

/** Ends the session on this side. Safe to call twice: the first call wins. */
async function finish(r: Run, reason: LiveEndReason): Promise<void> {
  if (r.finished) return;
  r.finished = true;
  if (run === r) run = null;
  const turns = closeLiveTurns(liveTranscript.value);
  liveTranscript.value = turns;
  liveSummary.value = {
    reason,
    provider: r.provider,
    durationMs: Date.now() - r.startedAt,
    yourTurns: turns.filter((t) => t.role === "user").length,
    replies: turns.filter((t) => t.role === "model").length,
    usage: liveUsage.value,
  };
  liveActive.value = false;
  liveStarting.value = false;
  liveStartedAt.value = null;
  announcer(`Live session ended. ${liveEndMessage(reason)}`);
  const { capture, player } = r;
  r.capture = null;
  r.player = null;
  player?.flush();
  await Promise.allSettled([capture?.stop(), player?.close()]);
}

function onEvent(r: Run, ev: LiveEvent): void {
  if (r.finished) return;
  switch (ev.kind) {
    case "audio":
      r.replying = true;
      if (!r.muted) r.player?.push(ev.pcm16_base64);
      return;
    case "user_text":
      liveTranscript.value = applyLiveText(liveTranscript.value, "user", ev.text, ev.done);
      return;
    case "model_text":
      liveTranscript.value = applyLiveText(liveTranscript.value, "model", ev.text, ev.done);
      return;
    case "interrupted":
      // The learner spoke over the reply: what was queued must not keep playing.
      r.player?.flush();
      r.replying = r.muted = false;
      liveTranscript.value = closeLiveTurns(liveTranscript.value);
      return;
    case "turn_done":
      r.replying = r.muted = false;
      liveTranscript.value = closeLiveTurns(liveTranscript.value);
      return;
    case "usage": {
      const prev = liveUsage.value;
      // OpenAI reports each reply on its own (`response.done`), so the session
      // figure is the sum. Gemini: the latest report is shown (unverified).
      const add = (before: number | null, now: number | null) =>
        now === null ? before : r.provider === "openai" ? (before ?? 0) + now : now;
      liveUsage.value = {
        input: add(prev.input, ev.input_tokens),
        output: add(prev.output, ev.output_tokens),
      };
      return;
    }
    case "warning":
      liveNotice.value =
        ev.remaining_secs >= 60
          ? "About a minute left. The session will end at your time cap."
          : `About ${ev.remaining_secs} seconds left. The session will end at your time cap.`;
      announcer(liveNotice.value);
      return;
    case "go_away":
      liveNotice.value = "The provider will end this session soon.";
      announcer(liveNotice.value);
      return;
    case "error": {
      const base = liveCodeMessage(ev.code);
      liveError.value = ev.message ? `${base} (${ev.message})` : base;
      return;
    }
    case "ended":
      void finish(r, ev.reason);
  }
}

/**
 * Open a session. Refusals (`LIVE_*`) and audio failures land in `liveError`;
 * nothing throws. A second call while one runs or opens is dropped.
 */
export async function startLive(scenario: LiveScenario): Promise<void> {
  if (run || liveStarting.value) return;
  resetLiveState();
  liveStarting.value = true;
  const r: Run = {
    id: null,
    provider: "gemini",
    player: null,
    capture: null,
    startedAt: Date.now(),
    finished: false,
    replying: false,
    muted: false,
  };
  run = r;
  try {
    const prefs = await ipc().getPreferences();
    r.provider = isProvider(prefs.live_provider) ? prefs.live_provider : "gemini";
    liveProviderInUse.value = r.provider;
    liveCapMinutes.value = prefs.live_max_minutes;
    // Before the socket opens: if audio cannot work in this build, nothing leaves the device.
    r.player = liveAudio().createPlayer();

    const started = await ipc().liveStart(r.provider, scenario, (ev) => onEvent(r, ev));
    r.id = started.session_id;
    // The provider can end the session before the start call returns.
    if (r.finished) return;
    r.startedAt = Date.now();
    liveStartedAt.value = r.startedAt;
    liveActive.value = true;
    liveStarting.value = false;
    announcer("Live session started. Audio is leaving this device.");

    const id = started.session_id;
    try {
      r.capture = await liveAudio().startCapture({
        ...(prefs.mic_device_id ? { deviceId: prefs.mic_device_id } : {}),
        inputSampleRate: started.input_sample_rate,
        onFrame: (bytes) => {
          if (r.finished) return;
          ipc()
            .liveSendAudio(id, bytes)
            .catch((e) => {
              // A dropped frame is allowed; a session that is gone is not a reason to keep sending.
              if (hasLivePrefix(e, "LIVE_NO_SESSION:")) void finish(r, "error");
            });
        },
      });
      // The session may have ended while the microphone was opening.
      if (r.finished) await r.capture.stop();
    } catch (e) {
      liveError.value = friendlyMicError(e);
      // Local state first: the stop's own `ended` event would otherwise
      // record this as a user stop.
      await finish(r, "error");
      await ipc()
        .liveStop(id)
        .catch(() => {});
    }
  } catch (e) {
    // A refusal or a start failure: nothing is running.
    if (!r.finished) {
      r.finished = true;
      if (run === r) run = null;
      liveStarting.value = false;
      liveActive.value = false;
      liveStartedAt.value = null;
      // An `Error` comes from this side (the audio seam); a string is the backend's.
      liveError.value = e instanceof Error ? e.message : friendlyLiveError(e);
      await Promise.allSettled([r.player?.close()]);
    }
  }
}

/** Stop the session. Safe with none running, and safe to call twice. */
export async function stopLive(): Promise<void> {
  const r = run;
  if (!r || r.finished) return;
  // The microphone goes first, so no more audio leaves while the stop is in flight.
  const capture = r.capture;
  r.capture = null;
  await capture?.stop().catch(() => {});
  if (r.id !== null) {
    try {
      await ipc().liveStop(r.id);
    } catch (e) {
      // "No such session" means it already ended on the other side.
      if (!hasLivePrefix(e, "LIVE_NO_SESSION:")) liveError.value = friendlyLiveError(e);
    }
  }
  await finish(r, "user");
}

/** Cut the reply short: the local queue is dropped and the provider is told. */
export async function interruptLive(): Promise<void> {
  const r = run;
  if (!r || r.finished || r.id === null) return;
  r.player?.flush();
  r.muted = r.replying;
  try {
    await ipc().liveInterrupt(r.id);
  } catch (e) {
    if (!hasLivePrefix(e, "LIVE_NO_SESSION:")) liveError.value = friendlyLiveError(e);
  }
}

/**
 * Record (or withdraw, with 0) acceptance of the consent text. Consent is a
 * preference the webview writes, like `check_updates`; the backend checks it
 * again in `live_start`. Returns the saved (sanitized) preferences.
 */
export async function saveLiveConsent(version: number): Promise<Preferences> {
  const prefs = await ipc().getPreferences();
  return ipc().setPreferences({ ...prefs, live_consented_version: version });
}

/** The session's id, for tests. */
export function liveSessionId(): string | null {
  return run?.id ?? null;
}
