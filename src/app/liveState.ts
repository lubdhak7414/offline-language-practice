import { signal } from "@preact/signals";

import type { LiveEndReason, LiveProvider } from "../ipc/types";
import type { LiveTurn } from "../lib/liveTranscript";

/**
 * Live conversation state shared by App, Settings, the banner and the Live
 * route without prop drilling. Written by `liveSession.ts` and by Settings
 * (`liveEnabled`); everything else only reads.
 */

/** The saved `live_enabled` preference. Gates the nav item and the route. */
export const liveEnabled = signal(false);

/** True from a successful start until the session ends. Drives the banner. */
export const liveActive = signal(false);
/** A start is in flight (the socket is opening). */
export const liveStarting = signal(false);

export const liveTranscript = signal<LiveTurn[]>([]);
/** `Date.now()` at start, or null while no session runs. */
export const liveStartedAt = signal<number | null>(null);
/** What the provider last reported, in tokens. Null until it reports. */
export const liveUsage = signal<{ input: number | null; output: number | null }>({
  input: null,
  output: null,
});
export const liveProviderInUse = signal<LiveProvider>("gemini");
/** The cap this session runs under, in minutes. */
export const liveCapMinutes = signal(10);

/** A calm message (a warning, a heads-up). Errors go to `liveError`. */
export const liveNotice = signal<string | null>(null);
export const liveError = signal<string | null>(null);

export type LiveSummary = {
  reason: LiveEndReason;
  provider: LiveProvider;
  durationMs: number;
  /** Turns the learner spoke, and replies heard. */
  yourTurns: number;
  replies: number;
  usage: { input: number | null; output: number | null };
};
export const liveSummary = signal<LiveSummary | null>(null);

/** Back to a clean slate (a new start, and tests). */
export function resetLiveState(): void {
  liveActive.value = false;
  liveStarting.value = false;
  liveTranscript.value = [];
  liveStartedAt.value = null;
  liveUsage.value = { input: null, output: null };
  liveNotice.value = null;
  liveError.value = null;
  liveSummary.value = null;
}
