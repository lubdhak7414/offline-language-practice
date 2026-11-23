import { describe, expect, it, vi } from "vitest";

import { DEFAULT_LIVE_MODEL, LIVE_CONSENT_VERSION } from "../lib/live";
import { normalizeLint, setIpc, ipc, tauriIpc } from "./commands";
import { createMockIpc, DEFAULT_LIVE_SCRIPT, makeUpdate, sanitizePrefs } from "./mock";
import type { DownloadEvent, Ipc, LiveEvent, Preferences, UpdateEvent } from "./types";

describe("lint normalization", () => {
  const diag = { start: 0, end: 3, message: "m", suggestions: [] };

  it("accepts the current {diags, truncated} shape", () => {
    expect(normalizeLint({ diags: [diag], truncated: true })).toEqual({
      diags: [diag],
      truncated: true,
    });
  });

  it("accepts the legacy bare array", () => {
    // Older backends returned a bare array. Every route downstream sees one
    // shape, so this compatibility wart lives here and nowhere else.
    expect(normalizeLint([diag])).toEqual({ diags: [diag], truncated: false });
  });

  it("tolerates a missing diags field", () => {
    expect(
      normalizeLint({ truncated: false } as unknown as { diags: []; truncated: boolean }),
    ).toEqual({ diags: [], truncated: false });
  });
});

describe("Ipc implementations", () => {
  // Both satisfy `Ipc` structurally, so a command added to the interface
  // without a mock counterpart is a compile error, not a runtime surprise.
  const impls: Array<[string, Ipc]> = [
    ["tauriIpc", tauriIpc],
    ["mock", createMockIpc()],
  ];

  const methods = Object.keys(tauriIpc) as Array<keyof Ipc>;

  it.each(impls)("%s implements every command", (_name, impl) => {
    for (const m of methods) {
      expect(typeof impl[m]).toBe("function");
    }
  });

  it("exposes exactly the commands the backend registers", () => {
    expect(methods.sort()).toEqual(
      [
        "addCard",
        "addPrompt",
        "backupDatabase",
        "buryCard",
        "cancelDownloads",
        "checkForUpdate",
        "createDeck",
        "deleteCard",
        "deleteDeck",
        "deletePrompt",
        "downloadModels",
        "dueCards",
        "endSession",
        "epReport",
        "exportData",
        "getDailyLimits",
        "getPreferences",
        "getPrompt",
        "getRetention",
        "getVoice",
        "gradeCard",
        "importData",
        "installUpdate",
        "lintText",
        "listAttempts",
        "listCards",
        "listCustomPrompts",
        "listDecks",
        "listModelCatalog",
        "listTags",
        "listVoices",
        "liveClearKey",
        "liveInterrupt",
        "liveSendAudio",
        "liveSetKey",
        "liveStart",
        "liveStatus",
        "liveStop",
        "liveTestKey",
        "modelStatus",
        "modelsDir",
        "nextPrompt",
        "optimizeParameters",
        "pauseDownloads",
        "pickOpenPath",
        "pickSavePath",
        "recentReviews",
        "renameDeck",
        "restartApp",
        "restoreDatabase",
        "saveDiagnostics",
        "resumeDownloads",
        "reviewStats",
        "scoreAttempt",
        "seedPrompts",
        "setCardTags",
        "setDailyLimits",
        "setPreferences",
        "setRetention",
        "sessionSummary",
        "setVoice",
        "startSession",
        "statsDaily",
        "statsForecast",
        "statsOverview",
        "statsPractice",
        "statsRetention",
        "suspendCard",
        "synthesizeSpeech",
        "transcribePcm",
        "undoReview",
        "updateCard",
        "updateInfo",
      ].sort(),
    );
  });
});

describe("setIpc", () => {
  it("swaps the backend and restores it", () => {
    const mock = createMockIpc();
    const restore = setIpc(mock);
    expect(ipc()).toBe(mock);
    restore();
    expect(ipc()).toBe(tauriIpc);
  });
});

describe("mock backend", () => {
  it("records calls and keeps state across them", async () => {
    // An empty seed, not the default fixture deck: this test is about call
    // recording and persistence, not the realistic sample data.
    const mock = createMockIpc({ decks: [{ id: "default", name: "Default" }], cards: [] });
    const id = await mock.addCard("default", "front", "back");
    const cards = await mock.listCards("default");
    expect(cards).toEqual([
      { id, deck_id: "default", front: "front", back: "back", tags: [], suspended: false, buried_until: 0 },
    ]);
    expect(mock.calls.map((c) => c.name)).toEqual(["addCard", "listCards"]);
  });

  it("can be told to fail a specific command", async () => {
    const mock = createMockIpc({ fail: { modelStatus: new Error("nope") } });
    await expect(mock.modelStatus()).rejects.toThrow("nope");
  });
});

// The mock is a contract double: where the backend validates, clamps, defaults
// or refuses, the mock must too, or tests against it cannot fail. Each case
// here names the Rust it mirrors.
describe("mock fidelity", () => {
  it("buryCard with no hours uses the saved preference (lib.rs bury_card)", async () => {
    const mock = createMockIpc({ cards: [{ id: "c1", deck_id: "default", front: "F", back: "B" }] });
    const { bury_hours } = await mock.getPreferences();
    const before = Math.floor(Date.now() / 1000);
    const until = await mock.buryCard("c1");
    expect(until).toBeGreaterThanOrEqual(before + bury_hours * 3600);
    expect(until).toBeLessThanOrEqual(Math.floor(Date.now() / 1000) + bury_hours * 3600);
    expect(await mock.buryCard("c1", 0)).toBe(0);
    expect(await mock.buryCard("c1", -5)).toBe(0);
  });

  it("setPreferences returns the sanitized value (prefs.rs sanitize)", async () => {
    const mock = createMockIpc();
    const prefs = await mock.getPreferences();
    const saved = await mock.setPreferences({
      ...prefs,
      theme: "purple",
      dialect: "klingon",
      goal: "fame",
      day_cutoff_hour: 99,
      new_per_day: -5,
      review_per_day: 100_000,
      bury_hours: 999,
    });
    expect(saved).toMatchObject({
      theme: "system",
      dialect: "american",
      goal: "both",
      day_cutoff_hour: 23,
      new_per_day: 0,
      review_per_day: 9999,
      bury_hours: 168,
    });
    expect(await mock.getPreferences()).toEqual(saved);
  });

  it("sanitizePrefs keeps check_updates boolean (prefs.rs Preferences)", async () => {
    const prefs = await createMockIpc().getPreferences();
    expect(prefs.check_updates).toBe(false);
    expect(sanitizePrefs({ ...prefs, check_updates: "yes" as never }).check_updates).toBe(false);
    expect(sanitizePrefs({ ...prefs, check_updates: true }).check_updates).toBe(true);
  });

  it("sanitizePrefs clamps the daily speaking goal to 0..100 (prefs.rs sanitize)", async () => {
    const prefs = await createMockIpc().getPreferences();
    expect(prefs.practice_goal_attempts).toBe(5);
    expect(sanitizePrefs({ ...prefs, practice_goal_attempts: 9999 }).practice_goal_attempts).toBe(100);
    expect(sanitizePrefs({ ...prefs, practice_goal_attempts: -3 }).practice_goal_attempts).toBe(0);
  });

  it("sanitizePrefs trims the microphone id and drops an absurd one (prefs.rs sanitize)", async () => {
    const prefs = await createMockIpc().getPreferences();
    expect(sanitizePrefs({ ...prefs, mic_device_id: "  abc  " }).mic_device_id).toBe("abc");
    expect(sanitizePrefs({ ...prefs, mic_device_id: "x".repeat(257) }).mic_device_id).toBe("");
    expect(sanitizePrefs({ ...prefs, mic_device_id: "x".repeat(256) }).mic_device_id).toBe("x".repeat(256));
  });

  it("sanitizePrefs leaves valid values alone", async () => {
    const prefs = await createMockIpc().getPreferences();
    expect(sanitizePrefs(prefs)).toEqual(prefs);
  });

  it("a pause mid-download holds it until resume (download.rs Control)", async () => {
    const mock = createMockIpc();
    const events: DownloadEvent[] = [];
    let paused = false;
    const run = mock.downloadModels([], (e) => {
      events.push(e);
      if (e.kind === "progress" && !paused) {
        paused = true;
        void mock.pauseDownloads();
      }
    });
    for (let i = 0; i < 5; i++) await new Promise((r) => setTimeout(r, 0));
    const held = events.length;
    expect(events.some((e) => e.kind === "done")).toBe(false);
    expect(events[held - 1]?.kind).toBe("progress");

    await mock.resumeDownloads();
    await run;
    expect(events.length).toBeGreaterThan(held);
    expect(events[events.length - 1]?.kind).toBe("done");
  });

  it("a pause while idle is discarded, as begin() resets to running", async () => {
    const mock = createMockIpc();
    await mock.pauseDownloads();
    const events: DownloadEvent[] = [];
    await mock.downloadModels([], (e) => events.push(e));
    expect(events[events.length - 1]?.kind).toBe("done");
  });

  it("cancel wakes a paused download so it can stop", async () => {
    const mock = createMockIpc();
    const events: DownloadEvent[] = [];
    const run = mock.downloadModels([], (e) => {
      events.push(e);
      if (e.kind === "started") void mock.pauseDownloads();
    });
    for (let i = 0; i < 5; i++) await new Promise((r) => setTimeout(r, 0));
    await mock.cancelDownloads();
    await expect(run).rejects.toThrow("download cancelled");
    expect(events[events.length - 1]?.kind).toBe("cancelled");
    expect((await mock.listModelCatalog()).every((g) => !g.installed)).toBe(true);
  });

  it("a startup check is refused while update checks are off (updates.rs may_check)", async () => {
    const mock = createMockIpc({ update: { available: makeUpdate() } });
    await expect(mock.checkForUpdate("startup")).rejects.toBe(
      "UPDATE_REFUSED: update checks are turned off",
    );
    // The call is still recorded, as the backend still receives it.
    expect(mock.calls.map((c) => c.name)).toContain("checkForUpdate");
    // A click is consent on its own.
    expect(await mock.checkForUpdate("manual")).toMatchObject({ version: "0.2.0" });

    const optedIn = createMockIpc({
      preferences: { check_updates: true },
      update: { available: makeUpdate() },
    });
    expect(await optedIn.checkForUpdate("startup")).toMatchObject({ version: "0.2.0" });
  });

  it("a check reports can_install from the install mode (lib.rs check_for_update)", async () => {
    const notify = createMockIpc({ update: { mode: "notify", available: makeUpdate() } });
    expect((await notify.checkForUpdate("manual"))?.can_install).toBe(false);
    expect(await createMockIpc().checkForUpdate("manual")).toBeNull();
  });

  it("install refuses in notify mode, then when busy, then with nothing pending — in that order (lib.rs install_update)", async () => {
    const notify = createMockIpc({ update: { mode: "notify", available: makeUpdate() } });
    await notify.checkForUpdate("manual");
    await expect(notify.installUpdate(() => {})).rejects.toMatch(/^UPDATE_NOT_SUPPORTED: /);

    const mock = createMockIpc({ update: { available: makeUpdate() } });
    // Nothing pending yet.
    await expect(mock.installUpdate(() => {})).rejects.toMatch(/^UPDATE_NONE: /);
    await mock.checkForUpdate("manual");
    const events: UpdateEvent[] = [];
    const first = mock.installUpdate((e) => events.push(e));
    // Busy wins over "nothing pending": a second install while one runs.
    await expect(mock.installUpdate(() => {})).rejects.toMatch(/^UPDATE_BUSY: /);
    await expect(mock.checkForUpdate("manual")).rejects.toMatch(/^UPDATE_BUSY: /);
    await first;
    expect(events.map((e) => e.kind)).toEqual([
      "started",
      "progress",
      "verifying",
      "installing",
      "installed",
    ]);
  });

  it("restartApp before an install is refused (lib.rs restart_app)", async () => {
    const mock = createMockIpc({ update: { available: makeUpdate() } });
    await expect(mock.restartApp()).rejects.toMatch(/^UPDATE_NONE: /);
    await mock.checkForUpdate("manual");
    await mock.installUpdate(() => {});
    await expect(mock.restartApp()).resolves.toBeUndefined();
  });

  it("live preferences default off and unconsented (prefs.rs Preferences)", async () => {
    const prefs = await createMockIpc().getPreferences();
    expect(prefs).toMatchObject({
      live_enabled: false,
      live_provider: "gemini",
      live_model: DEFAULT_LIVE_MODEL,
      live_consented_version: 0,
      live_max_minutes: 10,
    });
  });

  it("sanitizePrefs applies the live rules (prefs.rs sanitize)", async () => {
    const prefs = await createMockIpc().getPreferences();
    const s = (over: Partial<Preferences>) => sanitizePrefs({ ...prefs, ...over });
    expect(s({ live_enabled: "yes" as never }).live_enabled).toBe(false);
    expect(s({ live_enabled: true }).live_enabled).toBe(true);
    expect(s({ live_provider: "claude" }).live_provider).toBe("gemini");
    expect(s({ live_provider: "openai" }).live_provider).toBe("openai");
    expect(s({ live_model: "gpt-realtime-2.1" }).live_model).toBe("gpt-realtime-2.1");
    for (const bad of ["", "has space", "slash/model", "é", "x".repeat(65)]) {
      expect(s({ live_model: bad }).live_model).toBe(DEFAULT_LIVE_MODEL);
    }
    expect(s({ live_model: "x".repeat(64) }).live_model).toBe("x".repeat(64));
    expect(s({ live_max_minutes: 0 }).live_max_minutes).toBe(1);
    expect(s({ live_max_minutes: 99 }).live_max_minutes).toBe(30);
    expect(s({ live_consented_version: -4 }).live_consented_version).toBe(0);
    expect(s({ live_consented_version: 5000 }).live_consented_version).toBe(1000);
  });

  it("sanitizePrefs counts the microphone id in code points (prefs.rs chars().count())", async () => {
    const prefs = await createMockIpc().getPreferences();
    // 256 astral characters are 512 UTF-16 units but 256 characters.
    const astral = "\u{1F600}".repeat(256);
    expect(sanitizePrefs({ ...prefs, mic_device_id: astral }).mic_device_id).toBe(astral);
    expect(sanitizePrefs({ ...prefs, mic_device_id: astral + "x" }).mic_device_id).toBe("");
  });

  it("liveStart refuses in lib.rs order: disabled, consent, busy, key — and records each call", async () => {
    const enable = { live_enabled: true } as const;
    const off = createMockIpc({ live: { keys: ["gemini"] } });
    await expect(off.liveStart("gemini", "conversation", () => {})).rejects.toMatch(/^LIVE_DISABLED: /);

    // Enabled but not consented: consent comes before the key check.
    const unconsented = createMockIpc({ preferences: enable });
    await expect(unconsented.liveStart("gemini", "conversation", () => {})).rejects.toMatch(
      /^LIVE_CONSENT_REQUIRED: /,
    );

    const ready = { live_enabled: true, live_consented_version: LIVE_CONSENT_VERSION };
    const noKey = createMockIpc({ preferences: ready });
    await expect(noKey.liveStart("gemini", "conversation", () => {})).rejects.toMatch(/^LIVE_NO_KEY: /);
    expect(noKey.calls.map((c) => c.name)).toEqual(["liveStart"]);

    const mock = createMockIpc({ preferences: ready, live: { keys: ["gemini"], script: [] } });
    const first = await mock.liveStart("gemini", "conversation", () => {});
    expect(first.input_sample_rate).toBe(16000);
    // Busy wins over a missing key for the other provider.
    await expect(mock.liveStart("openai", "interview", () => {})).rejects.toMatch(/^LIVE_BUSY: /);
    await mock.liveStop(first.session_id);
    await expect(mock.liveStart("openai", "interview", () => {})).rejects.toMatch(/^LIVE_NO_KEY: /);
  });

  it("an old consent version is refused (live.rs LIVE_CONSENT_VERSION)", async () => {
    const mock = createMockIpc({
      preferences: { live_enabled: true, live_consented_version: LIVE_CONSENT_VERSION - 1 },
      live: { keys: ["gemini"] },
    });
    await expect(mock.liveStart("gemini", "conversation", () => {})).rejects.toMatch(
      /^LIVE_CONSENT_REQUIRED: /,
    );
  });

  it("liveStatus reports state before any key and never a key (lib.rs live_status)", async () => {
    const mock = createMockIpc();
    const status = await mock.liveStatus();
    expect(status.keys).toEqual([
      { provider: "gemini", has_key: false, storage: "none" },
      { provider: "openai", has_key: false, storage: "none" },
    ]);
    expect(status).toMatchObject({ enabled: false, consent_current: false, active: false });

    const after = await mock.liveSetKey("openai", "sk-secret-value");
    expect(after.keys.find((k) => k.provider === "openai")).toEqual({
      provider: "openai",
      has_key: true,
      storage: "keychain",
    });
    expect(JSON.stringify(after)).not.toContain("sk-secret-value");
    const cleared = await mock.liveClearKey("openai");
    expect(cleared.keys.every((k) => !k.has_key)).toBe(true);
  });

  it("without a keychain a key lasts this run only (live_keys.rs KeyStorage::Session)", async () => {
    const mock = createMockIpc({ live: { keychain: false } });
    const status = await mock.liveSetKey("gemini", "k");
    expect(status.keychain_available).toBe(false);
    expect(status.keys[0]).toEqual({ provider: "gemini", has_key: true, storage: "session" });
  });

  it("liveTestKey needs a stored key and is only recorded when called", async () => {
    const mock = createMockIpc({
      preferences: { live_enabled: true, live_consented_version: LIVE_CONSENT_VERSION },
    });
    expect(mock.calls).toEqual([]);
    await expect(mock.liveTestKey("gemini")).rejects.toMatch(/^LIVE_NO_KEY: /);
    await mock.liveSetKey("gemini", "k");
    await expect(mock.liveTestKey("gemini")).resolves.toEqual({ ok: true, code: null });
  });

  it("liveTestKey is refused while live is off or not consented (lib.rs live_test_key)", async () => {
    const off = createMockIpc({ live: { keys: ["gemini"] } });
    await expect(off.liveTestKey("gemini")).rejects.toMatch(/^LIVE_DISABLED: /);
    const unconsented = createMockIpc({ preferences: { live_enabled: true }, live: { keys: ["gemini"] } });
    await expect(unconsented.liveTestKey("gemini")).rejects.toMatch(/^LIVE_CONSENT_REQUIRED: /);
  });

  it("audio, interrupt and stop need the live session id (lib.rs live_send_audio)", async () => {
    const mock = createMockIpc({
      preferences: { live_enabled: true, live_consented_version: LIVE_CONSENT_VERSION },
      live: { keys: ["gemini"], script: [] },
    });
    const bytes = new Uint8Array([1, 2, 3, 4]);
    await expect(mock.liveSendAudio("nope", bytes)).rejects.toMatch(/^LIVE_NO_SESSION: /);
    const events: LiveEvent[] = [];
    const { session_id } = await mock.liveStart("gemini", "conversation", (e) => events.push(e));
    await expect(mock.liveSendAudio("other", bytes)).rejects.toMatch(/^LIVE_NO_SESSION: /);
    await mock.liveSendAudio(session_id, bytes);
    expect(mock.liveSim.frames()).toBe(1);
    await mock.liveInterrupt(session_id);
    await mock.liveStop(session_id);
    expect(events.map((e) => e.kind)).toEqual(["interrupted", "ended"]);
    expect(events[1]).toEqual({ kind: "ended", reason: "user" });
    await expect(mock.liveSendAudio(session_id, bytes)).rejects.toMatch(/^LIVE_NO_SESSION: /);
  });

  it("plays the scripted exchange, in order, after start returns", async () => {
    const mock = createMockIpc({
      preferences: { live_enabled: true, live_consented_version: LIVE_CONSENT_VERSION },
      live: { keys: ["gemini"] },
    });
    const events: LiveEvent[] = [];
    await mock.liveStart("gemini", "conversation", (e) => events.push(e));
    expect(events).toEqual([]);
    await vi.waitFor(() => expect(events.length).toBe(DEFAULT_LIVE_SCRIPT.length));
    expect(events).toEqual(DEFAULT_LIVE_SCRIPT);
  });

  it("turning live conversation off stops a running session (lib.rs set_preferences)", async () => {
    const mock = createMockIpc({
      preferences: { live_enabled: true, live_consented_version: LIVE_CONSENT_VERSION },
      live: { keys: ["gemini"], script: [] },
    });
    const events: LiveEvent[] = [];
    await mock.liveStart("gemini", "conversation", (e) => events.push(e));
    const prefs = await mock.getPreferences();
    await mock.setPreferences({ ...prefs, live_enabled: false });
    expect(events).toEqual([{ kind: "ended", reason: "disabled" }]);
    expect((await mock.liveStatus()).active).toBe(false);
  });

  it("refuses a second download while one is running", async () => {
    const mock = createMockIpc();
    let paused = false;
    const first = mock.downloadModels([], (e) => {
      // Once only: pausing on every "started" would re-pause the next model
      // after the resume below, and `first` would never settle.
      if (e.kind === "started" && !paused) {
        paused = true;
        void mock.pauseDownloads();
      }
    });
    for (let i = 0; i < 5; i++) await new Promise((r) => setTimeout(r, 0));
    await expect(mock.downloadModels([], () => {})).rejects.toBe("a download is already running");
    await mock.resumeDownloads();
    await first;
  });
});
