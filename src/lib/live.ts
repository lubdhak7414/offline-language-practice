import type { LiveEndReason, LiveErrorCode, LiveProvider, LiveScenario } from "../ipc/types";

/**
 * Pure rules for the optional online Live conversation feature.
 *
 * Several of these mirror Rust by hand (`LIVE_CONSENT_VERSION` in `live.rs`,
 * the model rule in `prefs.rs`); `contract.test.ts` pins the mock's copy.
 */

/** The consent text below is version 1. Bump it (here and in `live.rs`) when the text changes. */
export const LIVE_CONSENT_VERSION = 1;

/** The recommended Gemini model id. UNVERIFIED: confirm in spike S1 before release. */
export const DEFAULT_LIVE_MODEL = "gemini-3.8-live";
/** The id named in the OpenAI Realtime WebSocket page the guide read. */
export const DEFAULT_OPENAI_MODEL = "gpt-realtime-2.1";

/** prefs.rs: `^[A-Za-z0-9._-]{1,64}$`. */
export function isValidLiveModel(model: string): boolean {
  return /^[A-Za-z0-9._-]{1,64}$/.test(model);
}

export const LIVE_PROVIDERS: ReadonlyArray<{ id: LiveProvider; label: string; defaultModel: string }> = [
  { id: "gemini", label: "Google Gemini", defaultModel: DEFAULT_LIVE_MODEL },
  { id: "openai", label: "OpenAI", defaultModel: DEFAULT_OPENAI_MODEL },
];

export function providerLabel(id: string): string {
  return LIVE_PROVIDERS.find((p) => p.id === id)?.label ?? id;
}

export const LIVE_SCENARIOS: ReadonlyArray<{ id: LiveScenario; label: string; detail: string }> = [
  { id: "conversation", label: "Everyday conversation", detail: "Talk about your day, plans or anything else." },
  { id: "interview", label: "Job interview", detail: "Answer interview questions out loud." },
];

/** Shown in Settings and on the Live screen. Finalize after spike S1. */
export const LIVE_CONSENT_PARAGRAPHS: readonly string[] = [
  "Live conversation sends what you say, from your microphone, and the spoken replies to Google (Gemini) or OpenAI, whichever you choose, while a session runs. It uses your own API key, so the provider bills you directly. This app does not store the audio. The provider's terms apply. Under Google's free tier, Google may use the content to improve its products.",
  "Live conversation does not score your pronunciation; Practice does that on this computer. You can turn this off here at any time.",
];

/** The spend note: the learner pays the provider, and the cap is the limit. */
export const LIVE_SPEND_NOTE =
  "The provider bills you for the time a session runs. Your time cap stops every session, so it is also your spending limit.";

/** Shown where something else would open the microphone while a session holds it. */
export const LIVE_MIC_BUSY =
  "Live conversation is using the microphone. Stop the live session first, then try again.";

/** The Live screen's reminder, always visible. */
export const LIVE_NOT_SCORED =
  "Live conversation does not score your pronunciation. Use Practice for that.";

const ERROR_PREFIXES: ReadonlyArray<readonly [string, string]> = [
  ["LIVE_DISABLED:", "Live conversation is turned off. Turn it on in Settings."],
  ["LIVE_CONSENT_REQUIRED:", "Read and accept the notice below before you start."],
  ["LIVE_BUSY:", "A live session is already running."],
  ["LIVE_NO_KEY:", "Add your API key in Settings before you start."],
  ["LIVE_NO_SESSION:", "That live session is no longer running."],
  ["LIVE_PROVIDER:", "The provider reported a problem."],
];

/** True when a rejected IPC call carries this prefix. */
export function hasLivePrefix(e: unknown, prefix: string): boolean {
  return String(e).includes(prefix);
}

/** A learner-facing sentence for a rejected live command. */
export function friendlyLiveError(e: unknown): string {
  const s = String(e);
  for (const [prefix, message] of ERROR_PREFIXES) {
    if (s.includes(prefix)) return message;
  }
  return `Live conversation is unavailable: ${s}`;
}

const CODE_MESSAGES: Readonly<Record<LiveErrorCode, string>> = {
  no_network: "Could not reach the provider. Check your internet connection.",
  auth: "The provider did not accept your API key. Check the key in Settings.",
  forbidden: "Your key is not allowed to use this model. Check the model name and your account.",
  quota: "Your provider account is out of quota or rate limited. Try again later.",
  timeout: "The provider took too long to answer.",
  provider: "The provider reported a problem.",
  unknown: "Something went wrong.",
};

export function liveCodeMessage(code: LiveErrorCode): string {
  return CODE_MESSAGES[code];
}

const END_MESSAGES: Readonly<Record<LiveEndReason, string>> = {
  user: "You ended the session.",
  cap: "The session reached your time cap.",
  idle: "The session ended after a long silence.",
  provider: "The provider ended the session.",
  error: "The session ended because of an error.",
  disabled: "The session ended because live conversation was turned off.",
};

export function liveEndMessage(reason: LiveEndReason): string {
  return END_MESSAGES[reason];
}

/** "3:05". Whole seconds, never negative. */
export function formatClock(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const m = Math.floor(total / 60);
  const s = total % 60;
  return `${m}:${String(s).padStart(2, "0")}`;
}

/**
 * Published list prices in US dollars per million audio tokens, from the
 * design notes of 2026-11-23. UNVERIFIED until spike S1: they only feed a
 * figure that is labelled an estimate wherever it is shown.
 */
export const RATES_LAST_CHECKED = "2026-11-23";
const USD_PER_MILLION_TOKENS: Readonly<Record<LiveProvider, { input: number; output: number }>> = {
  gemini: { input: 3, output: 12 },
  openai: { input: 32, output: 64 },
};

/**
 * A rough cost for what the provider reported so far, or null before any
 * usage arrives (no number is better than a made-up zero). It assumes every
 * token is audio, which is the expensive case, so it leans high rather than
 * low. The provider's own bill is the real figure.
 */
export function estimateLiveCost(
  provider: LiveProvider,
  usage: { input: number | null; output: number | null },
): number | null {
  if (usage.input === null && usage.output === null) return null;
  const rate = USD_PER_MILLION_TOKENS[provider];
  return ((usage.input ?? 0) * rate.input + (usage.output ?? 0) * rate.output) / 1_000_000;
}

/** "about $0.02"; under a cent reads "under $0.01". */
export function formatEstimate(usd: number): string {
  if (usd < 0.005) return "under $0.01";
  return `about $${usd.toFixed(2)}`;
}
