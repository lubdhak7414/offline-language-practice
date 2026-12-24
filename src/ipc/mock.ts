/**
 * An in-memory backend for tests and for developing UI without a Rust build.
 *
 * It is a real implementation of `Ipc`, not a pile of stubs: decks and cards
 * persist across calls within one instance, so a test can add a card and then
 * see it in `listCards`. Anything a test needs to vary is an option.
 *
 * `mock.ts` must mirror what the backend actually returns — a mock that is a
 * phase behind hides the regression it exists to catch. When the shared
 * contracts in `ipc/types.ts` change, this file changes with them.
 */
import type {
  AttemptReport,
  AttemptRow,
  AvailableUpdate,
  BackupInfo,
  BackupResult,
  CardRow,
  DailyLimits,
  DayCount,
  DeckDeleteMode,
  DeckRow,
  DueCard,
  ExportDataArgs,
  ExportResult,
  ForecastDay,
  FluencyReport,
  ImportDataArgs,
  ImportSummary,
  Ipc,
  LintReport,
  LiveErrorCode,
  LiveEvent,
  LiveProvider,
  LiveStatus,
  LiveStorage,
  ModelGroup,
  ModelStatus,
  NextPromptArgs,
  Overview,
  Preferences,
  PromptView,
  PronScore,
  Rating,
  RetentionBucket,
  AddPromptArgs,
  PracticeDay,
  ScoreAttemptArgs,
  SessionSummary,
  SetDailyLimitsArgs,
  WordAlignment,
  RecentReview,
  ReviewStats,
  TagRow,
  UndoResult,
  UpdateEvent,
  UpdateInfo,
  VoiceInfo,
} from "./types";
import { DEFAULT_LIVE_MODEL, LIVE_CONSENT_VERSION, isValidLiveModel } from "../lib/live";
import { CUSTOM_TOPIC, MAX_CUSTOM_PROMPTS, validateCustomPrompt } from "../lib/customPrompt";

export type MockDeck = { id: string; name: string };
export type MockCard = {
  id: string;
  deck_id: string;
  front: string;
  back: string;
  tags?: string[];
  suspended?: boolean;
  buried_until?: number;
};

export type MockOptions = {
  decks?: MockDeck[];
  cards?: MockCard[];
  due?: DueCard[];
  modelStatus?: ModelStatus;
  catalog?: ModelGroup[];
  stats?: ReviewStats;
  voices?: VoiceInfo[];
  prompts?: PromptView[];
  /** Overrides the report `scoreAttempt` returns. */
  report?: Partial<AttemptReport>;
  lint?: LintReport;
  transcript?: string;
  retention?: number;
  preferences?: Partial<Preferences>;
  overview?: Partial<Overview>;
  daily?: DayCount[];
  /** Speaking-practice days `statsPractice` returns; default is a short sample with gaps. */
  practice?: PracticeDay[];
  forecast?: ForecastDay[];
  retentionBuckets?: RetentionBucket[];
  /** Practice history `listAttempts` starts with, newest first. */
  attempts?: AttemptRow[];
  /** What the next open/save dialog returns; `undefined` means "cancelled". */
  pickOpenPath?: string | null;
  pickSavePath?: string | null;
  /** Command names that should reject, mapped to the error thrown. */
  fail?: Partial<Record<keyof Ipc, unknown>>;
  /**
   * What the updater sees. `mode` defaults to "install" (an AppImage);
   * `available` defaults to null, meaning "you have the newest version".
   */
  update?: {
    mode?: "install" | "notify";
    available?: AvailableUpdate | null;
    bundle?: string | null;
  };
  /** The fake live session. */
  live?: {
    /** Keys already stored, by provider (storage follows `keychain`). */
    keys?: LiveProvider[];
    /** False simulates a desktop with no Secret Service: keys last this run only. Default true. */
    keychain?: boolean;
    /**
     * What a started session plays, in order, one event per `stepMs`.
     * Default is a short exchange ending in a usage report; `[]` plays nothing,
     * and a test can push its own events with `mock.liveSim.emit`.
     */
    script?: LiveEvent[];
    /** Milliseconds between scripted events. Default 0 (one macrotask each). */
    stepMs?: number;
    /** What `liveTestKey` answers for a stored key. Default `{ ok: true, code: null }`. */
    testResult?: { ok: boolean; code: LiveErrorCode | null };
  };
};

export type MockIpc = Ipc & {
  /** Every call made, in order — for asserting what the UI actually asked for. */
  calls: Array<{ name: keyof Ipc; args: unknown[] }>;
  /** Hooks into the fake live session, for tests. */
  liveSim: {
    /** Push an event to the running session, as the provider would. No-op when none runs. */
    emit(ev: LiveEvent): void;
    /** The running session's id, or null. */
    sessionId(): string | null;
    /** Audio frames `liveSendAudio` accepted. */
    frames(): number;
  };
};

/** A short, realistic exchange: the learner speaks, the partner answers, usage follows. */
export const DEFAULT_LIVE_SCRIPT: LiveEvent[] = [
  { kind: "user_text", text: "Hello, how", done: false },
  { kind: "user_text", text: " are you today?", done: false },
  { kind: "user_text", text: "", done: true },
  { kind: "model_text", text: "I am well, thank you. ", done: false },
  { kind: "audio", pcm16_base64: "AAAAAA==" },
  { kind: "model_text", text: "What did you do this morning?", done: false },
  { kind: "model_text", text: "", done: true },
  { kind: "turn_done" },
  { kind: "usage", input_tokens: 1200, output_tokens: 800 },
];

export function makePrompt(over: Partial<PromptView> = {}): PromptView {
  return {
    id: "builtin-conversation-1",
    category: "conversation",
    topic: "small talk",
    prompt_text: "Reply to a greeting:",
    target_text: "Hi, good to see you again.",
    level: 1,
    ...over,
  };
}

/** A newer release, as `check_for_update` reports it. */
export function makeUpdate(over: Partial<AvailableUpdate> = {}): AvailableUpdate {
  return {
    version: "0.2.0",
    current_version: "0.1.0",
    notes: "https://github.com/lubdhak7414/offline-language-practice/releases/tag/v0.2.0",
    date: "2026-10-01T12:00:00Z",
    can_install: true,
    ...over,
  };
}

/** updates.rs `PACKAGE_REASON` / `UNBUNDLED_REASON`, verbatim. */
const PACKAGE_REASON =
  "This copy was installed from a Linux package, so your package manager owns it. " +
  "Install the new version the same way you installed this one.";
const UNBUNDLED_REASON = "This copy was not installed from a release, so it cannot replace itself.";

export function makeDueCard(over: Partial<DueCard> = {}): DueCard {
  return {
    id: "card-1",
    front: "the front",
    back: "the back",
    deck_id: "default",
    deck_name: "Default",
    stability: 3.2,
    difficulty: 5.1,
    days_elapsed: 2,
    intervals: { "1": 0.2, "2": 1.4, "3": 4.6, "4": 9.8 },
    ...over,
  };
}

const clamp = (n: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, n));
const oneOf = <T extends string>(value: string, allowed: readonly T[], fallback: T): T =>
  (allowed as readonly string[]).includes(value) ? (value as T) : fallback;

/**
 * Mirrors src-tauri/src/prefs.rs `sanitize`, by hand — keep them in step.
 * `contract.test.ts` pins each clamp so a drift on this side is caught.
 */
export function sanitizePrefs(p: Preferences): Preferences {
  return {
    ...p,
    theme: oneOf(p.theme, ["system", "light", "dark"] as const, "system"),
    dialect: oneOf(p.dialect, ["american", "british", "canadian", "australian"] as const, "american"),
    goal: oneOf(p.goal, ["everyday", "interview", "both"] as const, "both"),
    day_cutoff_hour: clamp(p.day_cutoff_hour, 0, 23),
    new_per_day: clamp(p.new_per_day, 0, 9999),
    review_per_day: clamp(p.review_per_day, 0, 9999),
    bury_hours: clamp(p.bury_hours, 0, 168),
    // serde would refuse a non-boolean outright; anything but `true` is off,
    // so a malformed save can never turn update checks on.
    check_updates: p.check_updates === true,
    practice_goal_attempts: clamp(p.practice_goal_attempts, 0, 100),
    // prefs.rs: trimmed, and an id over 256 characters (code points, as
    // `chars().count()` counts them, not UTF-16 units) falls back to the default mic.
    mic_device_id: [...p.mic_device_id.trim()].length > 256 ? "" : p.mic_device_id.trim(),
    // Live conversation: anything but `true` is off, an unknown provider is
    // Gemini, a model id outside `^[A-Za-z0-9._-]{1,64}$` is the default.
    live_enabled: p.live_enabled === true,
    live_provider: oneOf(p.live_provider, ["gemini", "openai"] as const, "gemini"),
    live_model: isValidLiveModel(p.live_model) ? p.live_model : DEFAULT_LIVE_MODEL,
    live_consented_version: clamp(p.live_consented_version, 0, 1000),
    live_max_minutes: clamp(p.live_max_minutes, 1, 30),
  };
}

function startOfToday(): number {
  const d = new Date();
  d.setHours(0, 0, 0, 0);
  return d.getTime();
}

/** Same rule the backend documents: trim, collapse whitespace, lowercase. */
function normalizeTag(raw: string): string | null {
  const collapsed = raw.trim().replace(/\s+/g, "-").toLowerCase();
  return collapsed.length > 0 ? collapsed : null;
}

const DEFAULT_DECKS: MockDeck[] = [
  { id: "default", name: "Default" },
  { id: "travel", name: "Travel" },
  { id: "interview", name: "Interview prep" },
];

const DEFAULT_CARDS: MockCard[] = [
  { id: "card-1", deck_id: "default", front: "How's it going?", back: "Casual greeting.", tags: ["greetings"] },
  {
    id: "card-2",
    deck_id: "travel",
    front: "Could you point me to the station?",
    back: "Asking for directions.",
    tags: ["directions", "travel"],
  },
  {
    id: "card-3",
    deck_id: "travel",
    front: "I'd like a window seat, please.",
    back: "Requesting a preference.",
    tags: ["travel"],
    suspended: true,
  },
  {
    id: "card-4",
    deck_id: "interview",
    front: "Tell me about a time you solved a hard problem.",
    back: "Behavioral prompt: use a concrete example.",
    tags: ["behavioral", "interview"],
  },
  {
    id: "card-5",
    deck_id: "interview",
    front: "What are your salary expectations?",
    back: "Answer with a range, tied to research.",
    tags: ["interview"],
    buried_until: Math.floor(Date.now() / 1000) + 3600,
  },
];

const DEFAULT_PREFERENCES: Preferences = {
  dialect: "american",
  theme: "system",
  day_cutoff_hour: 4,
  tts_voice: "",
  new_per_day: 20,
  review_per_day: 200,
  bury_hours: 20,
  // Mirrors the backend default: a fresh database has not been onboarded.
  // Tests that want the main shell pass `preferences: { onboarded: true }`.
  onboarded: true,
  goal: "both",
  // Mirrors the backend default: update checks are opt-in.
  check_updates: false,
  practice_goal_attempts: 5,
  mic_device_id: "",
  // Mirrors the backend defaults: live conversation is off and unconsented.
  live_enabled: false,
  live_provider: "gemini",
  live_model: DEFAULT_LIVE_MODEL,
  live_consented_version: 0,
  live_max_minutes: 10,
};

/** ~30 days of daily counts with a couple of gaps, so charts have to cope. */
function defaultDaily(): DayCount[] {
  const start = Math.floor(Date.now() / 1000 / 86_400) * 86_400 - 29 * 86_400;
  const out: DayCount[] = [];
  for (let i = 0; i < 30; i += 1) {
    const day = start + i * 86_400;
    // Two gap days (nothing reviewed), the rest a plausible small count.
    const isGap = i === 5 || i === 17;
    const reviews = isGap ? 0 : 4 + ((i * 7) % 11);
    const again = isGap ? 0 : Math.floor(reviews / 5);
    out.push({ day, reviews, again });
  }
  return out;
}

function defaultPractice(): PracticeDay[] {
  const start = Math.floor(Date.now() / 1000 / 86_400) * 86_400 - 29 * 86_400;
  return Array.from({ length: 30 }, (_, i) => {
    const attempts = i % 3 === 0 ? 0 : 1 + (i % 4);
    return {
      day: start + i * 86_400,
      attempts,
      scored: attempts === 0 || i % 5 === 0 ? 0 : attempts,
      // Days with only free speaking, or none, have no pronunciation average.
      avg_pron: attempts === 0 || i % 5 === 0 ? null : 55 + ((i * 3) % 30),
      avg_wpm: attempts === 0 ? null : 110 + (i % 20),
    };
  });
}

function defaultForecast(): ForecastDay[] {
  const start = Math.floor(Date.now() / 1000 / 86_400) * 86_400;
  return Array.from({ length: 14 }, (_, i) => ({
    day: start + i * 86_400,
    due: i === 0 ? 12 : 3 + ((i * 5) % 9),
  }));
}

function defaultRetention(): RetentionBucket[] {
  const start = Math.floor(Date.now() / 1000 / 86_400) * 86_400 - 6 * 7 * 86_400;
  return Array.from({ length: 6 }, (_, i) => {
    const n = 20 + i * 4;
    const ok = Math.round(n * (0.86 + i * 0.01));
    return { day: start + i * 7 * 86_400, n, ok, rate: ok / n };
  });
}

export function createMockIpc(options: MockOptions = {}): MockIpc {
  const decks: MockDeck[] = [...(options.decks ?? DEFAULT_DECKS)];
  const cards: CardRow[] = (options.cards ?? DEFAULT_CARDS).map((c) => ({
    id: c.id,
    deck_id: c.deck_id,
    front: c.front,
    back: c.back,
    tags: [...(c.tags ?? [])],
    suspended: c.suspended ?? false,
    buried_until: c.buried_until ?? 0,
  }));
  const due: DueCard[] = [...(options.due ?? [])];
  const reviews: RecentReview[] = [];
  const attempts: AttemptRow[] = [...(options.attempts ?? [])];
  // Every report `scoreAttempt` produced, by session, for `sessionSummary`.
  const sessionLog: Array<{ sessionId: string | undefined; report: AttemptReport }> = [];
  const prompts: PromptView[] = [...(options.prompts ?? [makePrompt()])];
  let retention = options.retention ?? 0.9;
  let preferences: Preferences = { ...DEFAULT_PREFERENCES, ...options.preferences };
  const dailyLimits = new Map<string, DailyLimits>();
  let voice = preferences.tts_voice;
  let nextId = 1;
  let promptCursor = 0;

  // One undo slot, matching the backend's "newest review only" semantics
  // closely enough for the UI: grading pushes, undo pops.
  type UndoEntry = { review: RecentReview; card: DueCard | undefined; hadCard: boolean };
  const undoStack: UndoEntry[] = [];

  // Model catalog state. Mutable so a download flips `installed`, which is
  // what onboarding reads to decide the step is complete.
  const catalog: ModelGroup[] = (
    options.catalog ?? [
      {
        id: "asr",
        label: "Speech recognition",
        detail: "Listens to you and writes down what you said.",
        bytes: 377_860_032,
        installed: false,
      },
      {
        id: "tts",
        label: "Voice",
        detail: "Reads prompts and answers out loud.",
        bytes: 78_601_037,
        installed: false,
      },
    ]
  ).map((g) => ({ ...g }));
  // Mirrors download.rs `Control`: one job at a time, with pause, resume and
  // cancel observed at checkpoints before each file and between chunks.
  // Starting a job resets it to running, so a pause issued while idle is
  // discarded — as the backend's compare-exchange discards it — and cancel
  // wakes a paused job so it can observe the cancel instead of sleeping.
  type DownloadState = "idle" | "running" | "paused" | "cancelled";
  let downloadState: DownloadState = "idle";
  let downloadBusy = false;
  let wakers: Array<() => void> = [];
  const wakeDownload = () => {
    const pending = wakers;
    wakers = [];
    for (const wake of pending) wake();
  };
  /** Resolves `true` to carry on, `false` once cancelled. */
  const downloadCheckpoint = async (): Promise<boolean> => {
    for (;;) {
      if (downloadState === "cancelled") return false;
      if (downloadState !== "paused") return true;
      await new Promise<void>((resolve) => wakers.push(resolve));
    }
  };

  // Mirrors updates.rs `UpdateState` and the checks lib.rs makes before it:
  // one check-or-install at a time, `pending` holds the last check's
  // answer, `installed` gates restart.
  const updateMode = options.update?.mode ?? "install";
  const updateBundle =
    options.update && "bundle" in options.update
      ? (options.update.bundle ?? null)
      : updateMode === "install"
        ? "AppImage"
        : null;
  const updateInfo: UpdateInfo = {
    current_version: "0.1.0",
    mode: updateMode,
    reason:
      updateMode === "install"
        ? null
        : updateBundle === "deb" || updateBundle === "rpm"
          ? PACKAGE_REASON
          : UNBUNDLED_REASON,
    bundle: updateBundle,
    release_page: "https://github.com/lubdhak7414/offline-language-practice/releases",
  };
  let updateBusy = false;
  let pendingUpdate: AvailableUpdate | null = null;
  let updateInstalled = false;
  const refuse = (name: keyof Ipc, args: unknown[], message: string): Promise<never> => {
    calls.push({ name, args });
    return Promise.reject(message);
  };

  const calls: MockIpc["calls"] = [];
  const record = <T>(name: keyof Ipc, args: unknown[], value: T): Promise<T> => {
    calls.push({ name, args });
    if (options.fail && name in options.fail) {
      return Promise.reject(options.fail[name]);
    }
    return Promise.resolve(value);
  };

  const deckRow = (d: MockDeck): DeckRow => {
    const deckCards = cards.filter((c) => c.deck_id === d.id);
    const dueCount = deckCards.filter(
      (c) => !c.suspended && c.buried_until === 0,
    ).length;
    return {
      id: d.id,
      name: d.name,
      card_count: deckCards.length,
      due_count: Math.min(dueCount, 3),
      new_count: Math.max(0, deckCards.length - dueCount),
    };
  };

  const limitsFor = (deckId: string | null): DailyLimits => {
    const key = deckId ?? "";
    return (
      dailyLimits.get(key) ?? {
        deck_id: deckId,
        new_per_day: preferences.new_per_day,
        review_per_day: preferences.review_per_day,
      }
    );
  };

  // Mirrors live.rs / lib.rs `live_*`: the key store, one session at a time,
  // and the order of refusals in `live_start`. No socket exists here; the
  // scripted events stand in for what the provider would send.
  const keychainAvailable = options.live?.keychain ?? true;
  const keyStorage = new Map<LiveProvider, LiveStorage>();
  for (const p of options.live?.keys ?? []) keyStorage.set(p, keychainAvailable ? "keychain" : "session");
  type LiveSim = { id: string; onEvent: (ev: LiveEvent) => void };
  let liveSession: LiveSim | null = null;
  let liveSeq = 0;
  let liveFrames = 0;
  const liveTick = () => new Promise<void>((r) => setTimeout(r, options.live?.stepMs ?? 0));

  const liveStatusNow = (): LiveStatus => ({
    enabled: preferences.live_enabled,
    consent_current: preferences.live_consented_version >= LIVE_CONSENT_VERSION,
    consented_version: preferences.live_consented_version,
    provider: preferences.live_provider as LiveProvider,
    model: preferences.live_model,
    max_minutes: preferences.live_max_minutes,
    keychain_available: keychainAvailable,
    active: liveSession !== null,
    // Never a key and never a masked prefix: state only.
    keys: (["gemini", "openai"] as const).map((provider) => ({
      provider,
      has_key: keyStorage.has(provider),
      storage: keyStorage.get(provider) ?? "none",
    })),
  });

  const endLive = (reason: "user" | "disabled") => {
    const s = liveSession;
    if (!s) return;
    liveSession = null;
    s.onEvent({ kind: "ended", reason });
  };

  const playLiveScript = async (s: LiveSim) => {
    for (const ev of options.live?.script ?? DEFAULT_LIVE_SCRIPT) {
      await liveTick();
      if (liveSession !== s) return;
      s.onEvent(ev);
    }
  };

  return {
    calls,

    liveSim: {
      emit(ev) {
        liveSession?.onEvent(ev);
      },
      sessionId: () => liveSession?.id ?? null,
      frames: () => liveFrames,
    },

    transcribePcm(pcm, sampleRate, onPartial) {
      const text = options.transcript ?? "HELLO WORLD";
      onPartial(text);
      return record("transcribePcm", [pcm.byteLength, sampleRate], text);
    },

    synthesizeSpeech(text, onChunk, opts) {
      onChunk(new ArrayBuffer(8));
      return record("synthesizeSpeech", opts?.slow ? [text, opts] : [text], 22050);
    },

    listVoices() {
      return record("listVoices", [], options.voices ?? []);
    },

    lintText(text, dialect) {
      return record(
        "lintText",
        [text, dialect],
        options.lint ?? { diags: [], truncated: false },
      );
    },

    dueCards(args) {
      const pool = args.deckId ? due.filter((c) => c.deck_id === args.deckId) : due;
      return record("dueCards", [args], pool.slice(0, args.limit));
    },

    gradeCard(cardId: string, rating: Rating, tzOffsetMinutes?: number) {
      const card = due.find((c) => c.id === cardId);
      const review: RecentReview = {
        id: `log-${nextId++}`,
        card_id: cardId,
        rating,
        delta_t: 1,
        reviewed_at: Date.now(),
        ...(card ? { front: card.front } : {}),
      };
      reviews.unshift(review);
      const idx = due.findIndex((c) => c.id === cardId);
      const hadCard = idx >= 0;
      if (hadCard) due.splice(idx, 1);
      undoStack.push({ review, card, hadCard });
      return record("gradeCard", [cardId, rating, tzOffsetMinutes], due[0] ?? null);
    },

    undoReview() {
      const entry = undoStack.pop();
      if (!entry) return record("undoReview", [], null);
      const idx = reviews.findIndex((r) => r.id === entry.review.id);
      if (idx >= 0) reviews.splice(idx, 1);
      if (entry.hadCard && entry.card) due.unshift(entry.card);
      const result: UndoResult = {
        card_id: entry.review.card_id,
        front: entry.review.front ?? "",
        rating: entry.review.rating,
      };
      return record("undoReview", [], result);
    },

    recentReviews(limit: number) {
      return record("recentReviews", [limit], reviews.slice(0, limit));
    },

    reviewStats() {
      return record(
        "reviewStats",
        [],
        options.stats ?? {
          distinct_cards: 0,
          total_reviews: 0,
          trainable_cards: 0,
          train_items: 0,
          min_train_items: 32,
          min_trainable_cards: 8,
        },
      );
    },

    optimizeParameters() {
      return record("optimizeParameters", [], new Array(21).fill(0.5));
    },

    getRetention() {
      return record("getRetention", [], retention);
    },

    setRetention(next: number) {
      retention = next;
      return record("setRetention", [next], next);
    },

    listDecks() {
      return record("listDecks", [], decks.map(deckRow));
    },

    listCards(deckId?: string) {
      const out = deckId ? cards.filter((c) => c.deck_id === deckId) : [...cards];
      return record("listCards", [deckId], out.map((c) => ({ ...c, tags: [...c.tags] })));
    },

    addCard(deckId: string, front: string, back: string) {
      const id = `card-${nextId++}`;
      cards.push({ id, deck_id: deckId, front, back, tags: [], suspended: false, buried_until: 0 });
      return record("addCard", [deckId, front, back], id);
    },

    deleteCard(cardId: string) {
      const idx = cards.findIndex((c) => c.id === cardId);
      if (idx >= 0) cards.splice(idx, 1);
      return record("deleteCard", [cardId], undefined as void);
    },

    listTags() {
      const counts = new Map<string, number>();
      for (const c of cards) for (const t of c.tags) counts.set(t, (counts.get(t) ?? 0) + 1);
      const rows: TagRow[] = [...counts.entries()]
        .sort(([a], [b]) => a.localeCompare(b))
        .map(([name, card_count]) => ({ id: `tag-${name}`, name, card_count }));
      return record("listTags", [], rows);
    },

    setCardTags(cardId: string, tags: string[]) {
      const normalized = [...new Set(tags.map(normalizeTag).filter((t): t is string => t !== null))];
      const card = cards.find((c) => c.id === cardId);
      if (card) card.tags = normalized;
      return record("setCardTags", [cardId, tags], normalized);
    },

    suspendCard(cardId: string, suspended: boolean) {
      const card = cards.find((c) => c.id === cardId);
      if (card) card.suspended = suspended;
      return record("suspendCard", [cardId, suspended], undefined as void);
    },

    buryCard(cardId: string, hours?: number) {
      const card = cards.find((c) => c.id === cardId);
      // Mirrors lib.rs `bury_card`: omitted means the saved preference, only
      // an explicit 0 clears, and a negative value clamps to 0.
      const h = Math.max(0, hours ?? preferences.bury_hours);
      const until = h === 0 ? 0 : Math.floor(Date.now() / 1000) + h * 3600;
      if (card) card.buried_until = until;
      return record("buryCard", [cardId, hours], until);
    },

    getPreferences() {
      return record("getPreferences", [], { ...preferences });
    },

    setPreferences(prefs: Preferences) {
      // The backend returns the sanitized value, which can differ from what
      // was sent. Echoing input back would let a regression that ignores the
      // returned value pass every test.
      preferences = sanitizePrefs(prefs);
      voice = preferences.tts_voice;
      // lib.rs set_preferences: turning live conversation off stops a running session.
      if (!preferences.live_enabled) endLive("disabled");
      return record("setPreferences", [prefs], { ...preferences });
    },

    getDailyLimits(deckId?: string) {
      return record("getDailyLimits", [deckId], limitsFor(deckId ?? null));
    },

    setDailyLimits(args: SetDailyLimitsArgs) {
      const key = args.deckId ?? "";
      const value: DailyLimits = {
        deck_id: args.deckId ?? null,
        new_per_day: args.newPerDay,
        review_per_day: args.reviewPerDay,
      };
      dailyLimits.set(key, value);
      return record("setDailyLimits", [args], value);
    },

    exportData(args: ExportDataArgs) {
      const count = args.deckId
        ? cards.filter((c) => c.deck_id === args.deckId).length
        : cards.length;
      const result: ExportResult = { path: args.path, cards: count, bytes: count * 128 };
      return record("exportData", [args], result);
    },

    importData(args: ImportDataArgs) {
      const result: ImportSummary = {
        decks_created: 0,
        cards_created: 1,
        cards_updated: 0,
        reviews_imported: 0,
        skipped: 0,
        warnings: [],
      };
      return record("importData", [args], result);
    },

    backupDatabase(path: string) {
      const result: BackupResult = { path, bytes: 4096 };
      return record("backupDatabase", [path], result);
    },

    restoreDatabase(path: string) {
      const result: BackupInfo = { cards: cards.length, reviews: reviews.length, decks: decks.length };
      return record("restoreDatabase", [path], result);
    },

    statsOverview(tzOffsetMinutes?: number) {
      const overview: Overview = {
        total_reviews: 214,
        reviews_today: 12,
        streak_days: 6,
        attempts_today: attempts.filter((a) => a.created_at >= startOfToday()).length,
        cards_total: cards.length,
        cards_new: 2,
        cards_learning: 1,
        cards_mature: cards.length - 3,
        retention_30d: 0.91,
        practice_ms_30d: 5_400_000,
        attempts_total: 48,
        ...options.overview,
      };
      return record("statsOverview", [tzOffsetMinutes], overview);
    },

    statsDaily(days: number, tzOffsetMinutes?: number) {
      const rows = options.daily ?? defaultDaily();
      return record("statsDaily", [days, tzOffsetMinutes], rows.slice(-days));
    },

    statsPractice(days: number, tzOffsetMinutes?: number) {
      const rows = options.practice ?? defaultPractice();
      return record("statsPractice", [days, tzOffsetMinutes], rows.slice(-days));
    },

    statsForecast(days: number, tzOffsetMinutes?: number) {
      const rows = options.forecast ?? defaultForecast();
      return record("statsForecast", [days, tzOffsetMinutes], rows.slice(0, days));
    },

    statsRetention(days: number, bucketDays: number, tzOffsetMinutes?: number) {
      const rows = options.retentionBuckets ?? defaultRetention();
      return record("statsRetention", [days, bucketDays, tzOffsetMinutes], rows);
    },

    getVoice() {
      return record("getVoice", [], voice);
    },

    setVoice(voiceId: string) {
      voice = voiceId;
      preferences = { ...preferences, tts_voice: voiceId };
      return record("setVoice", [voiceId], voiceId);
    },

    pickOpenPath(opts: { title: string; extensions: string[] }) {
      return record("pickOpenPath", [opts], options.pickOpenPath ?? null);
    },

    pickSavePath(opts: { title: string; defaultName: string; extensions: string[] }) {
      return record("pickSavePath", [opts], options.pickSavePath ?? null);
    },

    startSession(kind: string) {
      // `calls` already carries the kind, so nothing extra is tracked here.
      return record("startSession", [kind], "session-1");
    },

    endSession(sessionId: string) {
      return record("endSession", [sessionId], undefined as void);
    },

    // Known, accepted gap: the backend skips prompts already attempted in the
    // session (a NOT IN over `attempts`); this cycles through the pool. No
    // route depends on the skip, so no test can be misled by it yet.
    nextPrompt(args: NextPromptArgs) {
      const pool = prompts.filter(
        (p) =>
          (args.category === undefined || p.category === args.category) &&
          (args.level === undefined || p.level === args.level),
      );
      const next = pool[promptCursor % Math.max(1, pool.length)];
      promptCursor += 1;
      return record("nextPrompt", [args], next ?? null);
    },

    getPrompt(promptId: string) {
      return record("getPrompt", [promptId], prompts.find((p) => p.id === promptId) ?? null);
    },

    addPrompt(args: AddPromptArgs) {
      const v = validateCustomPrompt(args);
      if (!v.ok) return refuse("addPrompt", [args], `bad input: ${v.message}`);
      if (prompts.filter((p) => p.id.startsWith("custom-")).length >= MAX_CUSTOM_PROMPTS) {
        return refuse("addPrompt", [args], `bad input: you can keep up to ${MAX_CUSTOM_PROMPTS} prompts of your own; delete some first`);
      }
      const prompt: PromptView = {
        id: `custom-${nextId++}`,
        category: v.value.category,
        topic: CUSTOM_TOPIC,
        prompt_text: v.value.prompt_text,
        target_text: v.value.target_text,
        level: v.value.level,
      };
      prompts.push(prompt);
      return record("addPrompt", [args], prompt);
    },

    listCustomPrompts() {
      const mine = prompts.filter((p) => p.id.startsWith("custom-")).reverse();
      return record("listCustomPrompts", [], mine);
    },

    deletePrompt(promptId: string) {
      const i = prompts.findIndex((p) => p.id === promptId && p.id.startsWith("custom-"));
      if (i < 0) return refuse("deletePrompt", [promptId], "bad input: no such prompt of your own");
      prompts.splice(i, 1);
      return record("deletePrompt", [promptId], undefined as void);
    },

    seedPrompts() {
      return record("seedPrompts", [], prompts.length);
    },

    scoreAttempt(args: ScoreAttemptArgs) {
      const transcript = options.transcript ?? "HELLO WORLD";
      const scored = args.targetText !== undefined && args.targetText !== "";
      const alignment: WordAlignment | null = scored
        ? {
            ops: [{ kind: "match", hyp_index: 0, target_index: 0, word: "HELLO" }],
            matched: 1,
            substituted: 0,
            inserted: 0,
            deleted: 0,
            accuracy: 100,
          }
        : null;
      // Mirrors the real backend: a read-aloud prompt comes back acoustically
      // scored, free speaking comes back with no pronunciation number at all.
      const pron: PronScore | null = scored
        ? {
            overall: 100,
            words: [
              {
                word: "HELLO",
                start_ms: 0,
                end_ms: 400,
                gop: -0.01,
                score: 100,
                verdict: "good",
              },
            ],
            target_logprob: -2.5,
            free_logprob: -1.5,
            normalized_conf: 0.9,
          }
        : null;
      const fluency: FluencyReport = {
        wpm: 120,
        articulation_wpm: 140,
        longest_pause_ms: 0,
        pause_count: 0,
        pauses: [],
        filler_count: 0,
        like_count: 0,
        hesitation_count: 0,
        speaking_ms: 1800,
        method: scored ? "aligned" : "energy",
        score: 88,
      };
      const report: AttemptReport = {
        attempt_id: `attempt-${nextId++}`,
        transcript,
        target_text: args.targetText ?? null,
        pron_method: scored ? "gop" : null,
        pron_overall: scored ? 100 : null,
        alignment,
        pron,
        fluency,
        lint: options.lint ?? { diags: [], truncated: false },
        grammar_score: 100,
        duration_ms: 2000,
        word_count: 2,
        overall: 96,
        overall_basis: scored
          ? ["pronunciation", "grammar", "fluency"]
          : ["grammar", "fluency"],
        ...options.report,
      };
      attempts.unshift({
        id: report.attempt_id,
        prompt_id: args.promptId ?? null,
        target_text: report.target_text,
        transcript: report.transcript,
        duration_ms: report.duration_ms,
        created_at: Date.now(),
        pron_overall: report.pron_overall,
        pron_method: report.pron_method,
        overall: report.overall,
      });
      sessionLog.push({ sessionId: args.sessionId, report });
      return record("scoreAttempt", [args], report);
    },

    // Mirrors practice.rs::session_summary: acoustic scores only in the
    // pronunciation average, null (never 0) when nothing was measured.
    sessionSummary(sessionId: string) {
      const mine = sessionLog.filter((e) => e.sessionId === sessionId).map((e) => e.report);
      const acoustic = mine.filter((r) => r.pron_method === "gop" && r.pron_overall !== null);
      const wpms = mine.flatMap((r) => (r.fluency ? [r.fluency.wpm] : []));
      const mean = (xs: number[]) => (xs.length === 0 ? null : xs.reduce((a, b) => a + b, 0) / xs.length);
      const counts = new Map<string, number>();
      for (const r of mine) {
        for (const w of r.pron?.words ?? []) {
          if (w.verdict === "unclear") counts.set(w.word.toLowerCase(), (counts.get(w.word.toLowerCase()) ?? 0) + 1);
        }
      }
      const avgPron = mean(acoustic.map((r) => r.pron_overall ?? 0));
      const summary: SessionSummary = {
        attempts: mine.length,
        scored: acoustic.length,
        avg_pron: avgPron === null ? null : Math.round(avgPron),
        avg_wpm: mean(wpms),
        practice_ms: mine.reduce((a, r) => a + r.duration_ms, 0),
        words_to_recheck: [...counts.entries()]
          .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
          .slice(0, 5)
          .map(([w]) => w),
      };
      return record("sessionSummary", [sessionId], summary);
    },

    listAttempts(sessionId: string | undefined, limit: number) {
      return record("listAttempts", [sessionId, limit], attempts.slice(0, limit));
    },

    createDeck(name: string) {
      const id = `deck-${nextId++}`;
      decks.push({ id, name });
      return record("createDeck", [name], id);
    },

    renameDeck(deckId: string, name: string) {
      const deck = decks.find((d) => d.id === deckId);
      if (deck) deck.name = name;
      return record("renameDeck", [deckId, name], undefined as void);
    },

    deleteDeck(deckId: string, mode: DeckDeleteMode) {
      const affected = cards.filter((c) => c.deck_id === deckId).length;
      if (mode === "move") {
        for (const c of cards) if (c.deck_id === deckId) c.deck_id = "default";
      } else {
        for (let i = cards.length - 1; i >= 0; i -= 1) {
          if (cards[i]?.deck_id === deckId) cards.splice(i, 1);
        }
      }
      const idx = decks.findIndex((d) => d.id === deckId);
      if (idx >= 0) decks.splice(idx, 1);
      return record("deleteDeck", [deckId, mode], affected);
    },

    updateCard(cardId: string, front: string, back: string) {
      const card = cards.find((c) => c.id === cardId);
      if (card) {
        card.front = front;
        card.back = back;
      }
      return record("updateCard", [cardId, front, back], undefined as void);
    },

    modelStatus() {
      return record(
        "modelStatus",
        [],
        options.modelStatus ?? { asr_model: true, asr_vocab: true, tts_voice: true },
      );
    },

    saveDiagnostics(path: string) {
      return record("saveDiagnostics", [path], undefined as void);
    },

    epReport() {
      return record("epReport", [], "inference: cpu");
    },

    listModelCatalog() {
      return record("listModelCatalog", [], catalog.map((g) => ({ ...g })));
    },

    modelsDir() {
      return record("modelsDir", [], "/home/you/.local/share/com.offline.practice/models");
    },

    /**
     * Replays the same event order the backend emits, so a UI test
     * exercises the real state machine rather than a single "done".
     * Groups it installs flip `installed` in `listModelCatalog`, because
     * that is what onboarding checks to decide it can move on.
     */
    async downloadModels(which, onEvent) {
      // A download that fails installs nothing, so reject before touching
      // `installed` — otherwise a "failed" download would still leave the
      // UI claiming the models are present.
      if (options.fail && "downloadModels" in options.fail) {
        return record("downloadModels", [which], [] as string[]);
      }
      // The backend refuses a second concurrent job rather than queueing it.
      if (downloadBusy) {
        calls.push({ name: "downloadModels", args: [which] });
        return Promise.reject("a download is already running");
      }
      const targets = catalog.filter(
        (g) => which.length === 0 || which.includes(g.id),
      );
      downloadBusy = true;
      downloadState = "running";
      const stop = (id: string): never => {
        onEvent({ kind: "cancelled", id });
        throw new Error("download cancelled");
      };
      try {
        const installed: string[] = [];
        let index = 0;
        for (const group of targets) {
          const file = `${group.id}.bin`;
          if (!(await downloadCheckpoint())) stop(group.id);
          onEvent({
            kind: "started",
            id: group.id,
            file,
            total: group.bytes,
            index,
            count: targets.length,
          });
          onEvent({
            kind: "progress",
            id: group.id,
            received: Math.floor(group.bytes / 2),
            total: group.bytes,
          });
          // Between chunks, where the backend checks too.
          if (!(await downloadCheckpoint())) stop(group.id);
          onEvent({ kind: "progress", id: group.id, received: group.bytes, total: group.bytes });
          onEvent({ kind: "verifying", id: group.id });
          onEvent({ kind: "installed", id: group.id, file });
          group.installed = true;
          installed.push(file);
          index += 1;
        }
        onEvent({ kind: "done", installed });
        return record("downloadModels", [which], installed);
      } finally {
        downloadBusy = false;
        downloadState = "idle";
      }
    },

    pauseDownloads() {
      if (downloadState === "running") downloadState = "paused";
      return record("pauseDownloads", [], undefined as void);
    },

    resumeDownloads() {
      if (downloadState === "paused") downloadState = "running";
      wakeDownload();
      return record("resumeDownloads", [], undefined as void);
    },

    cancelDownloads() {
      downloadState = "cancelled";
      wakeDownload();
      return record("cancelDownloads", [], undefined as void);
    },

    updateInfo() {
      return record("updateInfo", [], { ...updateInfo });
    },

    checkForUpdate(trigger) {
      // lib.rs check_for_update: consent (updates::may_check) first...
      if (trigger === "startup" && !preferences.check_updates) {
        return refuse("checkForUpdate", [trigger], "UPDATE_REFUSED: update checks are turned off");
      }
      // ...then the UpdateState singleton.
      if (updateBusy) {
        return refuse(
          "checkForUpdate",
          [trigger],
          "UPDATE_BUSY: an update check or install is already running",
        );
      }
      const available = options.update?.available ?? null;
      const found = available && { ...available, can_install: updateMode === "install" };
      // The backend stores whatever the check returned, including "none".
      pendingUpdate = found;
      return record("checkForUpdate", [trigger], found);
    },

    async installUpdate(onEvent: (ev: UpdateEvent) => void) {
      // lib.rs install_update, in its order: install mode, busy, pending.
      if (updateMode === "notify") {
        return refuse("installUpdate", [], `UPDATE_NOT_SUPPORTED: ${updateInfo.reason ?? ""}`);
      }
      if (updateBusy) {
        return refuse(
          "installUpdate",
          [],
          "UPDATE_BUSY: an update check or install is already running",
        );
      }
      if (!pendingUpdate) {
        return refuse("installUpdate", [], "UPDATE_NONE: check for an update first");
      }
      updateBusy = true;
      try {
        if (options.fail && "installUpdate" in options.fail) {
          return await record("installUpdate", [], undefined as void);
        }
        const total = 50_000_000;
        // A tick between events, so a second call can observe `busy`.
        const tick = () => new Promise<void>((r) => setTimeout(r, 0));
        onEvent({ kind: "started", total });
        await tick();
        onEvent({ kind: "progress", received: total, total });
        await tick();
        onEvent({ kind: "verifying" });
        onEvent({ kind: "installing" });
        await tick();
        updateInstalled = true;
        onEvent({ kind: "installed" });
        return await record("installUpdate", [], undefined as void);
      } finally {
        updateBusy = false;
      }
    },

    restartApp() {
      // lib.rs restart_app: refused until an install has finished.
      if (!updateInstalled) {
        return refuse("restartApp", [], "UPDATE_NONE: nothing has been installed to restart into");
      }
      return record("restartApp", [], undefined as void);
    },

    liveStatus() {
      return record("liveStatus", [], liveStatusNow());
    },

    liveSetKey(provider, key) {
      if (key.trim() === "") return refuse("liveSetKey", [provider, key], "the key is empty");
      // The key is stored and never echoed: the status carries state only.
      keyStorage.set(provider, keychainAvailable ? "keychain" : "session");
      return record("liveSetKey", [provider, key], liveStatusNow());
    },

    liveClearKey(provider) {
      keyStorage.delete(provider);
      return record("liveClearKey", [provider], liveStatusNow());
    },

    liveTestKey(provider) {
      // Explicit click only. lib.rs refuses unless live is on and consented
      // (the key goes to the provider), then when there is no key to send.
      if (!preferences.live_enabled) {
        return refuse("liveTestKey", [provider], "LIVE_DISABLED: live conversation is turned off");
      }
      if (preferences.live_consented_version < LIVE_CONSENT_VERSION) {
        return refuse(
          "liveTestKey",
          [provider],
          "LIVE_CONSENT_REQUIRED: accept the live conversation notice first",
        );
      }
      if (!keyStorage.has(provider)) {
        return refuse("liveTestKey", [provider], "LIVE_NO_KEY: no key is saved for this provider");
      }
      return record("liveTestKey", [provider], options.live?.testResult ?? { ok: true, code: null });
    },

    liveStart(provider, scenario, onEvent) {
      // lib.rs live_start, in its order, all before any socket: disabled,
      // consent, busy, key. The call is still recorded, as the backend still receives it.
      if (!preferences.live_enabled) {
        return refuse("liveStart", [provider, scenario], "LIVE_DISABLED: live conversation is turned off");
      }
      if (preferences.live_consented_version < LIVE_CONSENT_VERSION) {
        return refuse(
          "liveStart",
          [provider, scenario],
          "LIVE_CONSENT_REQUIRED: accept the live conversation notice first",
        );
      }
      if (liveSession) {
        return refuse("liveStart", [provider, scenario], "LIVE_BUSY: a live session is already running");
      }
      if (!keyStorage.has(provider)) {
        return refuse("liveStart", [provider, scenario], "LIVE_NO_KEY: no key is saved for this provider");
      }
      if (options.fail && "liveStart" in options.fail) {
        return record("liveStart", [provider, scenario], undefined as never);
      }
      liveSeq += 1;
      const session: LiveSim = { id: `live-session-${liveSeq}`, onEvent };
      liveSession = session;
      liveFrames = 0;
      // Events begin after the start call has returned, as they do over a channel.
      void Promise.resolve().then(() => playLiveScript(session));
      return record("liveStart", [provider, scenario], {
        session_id: session.id,
        input_sample_rate: provider === "gemini" ? 16000 : 24000,
        output_sample_rate: 24000,
      });
    },

    liveSendAudio(sessionId, pcm16) {
      // lib.rs live_send_audio: a mismatch or no session is LIVE_NO_SESSION.
      if (!liveSession || liveSession.id !== sessionId) {
        return refuse("liveSendAudio", [sessionId, pcm16], "LIVE_NO_SESSION: no such live session");
      }
      liveFrames += 1;
      return record("liveSendAudio", [sessionId, pcm16], undefined as void);
    },

    liveInterrupt(sessionId) {
      if (!liveSession || liveSession.id !== sessionId) {
        return refuse("liveInterrupt", [sessionId], "LIVE_NO_SESSION: no such live session");
      }
      // The provider answers an interrupt with its own `interrupted` event.
      liveSession.onEvent({ kind: "interrupted" });
      return record("liveInterrupt", [sessionId], undefined as void);
    },

    liveStop(sessionId) {
      if (!liveSession || liveSession.id !== sessionId) {
        return refuse("liveStop", [sessionId], "LIVE_NO_SESSION: no such live session");
      }
      endLive("user");
      return record("liveStop", [sessionId], undefined as void);
    },
  };
}
