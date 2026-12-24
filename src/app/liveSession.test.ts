import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { setIpc } from "../ipc/commands";
import { createMockIpc, type MockIpc, type MockOptions } from "../ipc/mock";
import { LIVE_CONSENT_VERSION } from "../lib/live";
import { fakeLiveAudio as fakeAudio } from "../test/fakeLiveAudio";
import { setLiveAudio, type LiveAudio } from "./liveAudio";
import { interruptLive, setLiveAnnouncer, startLive, stopLive } from "./liveSession";
import {
  liveActive,
  liveError,
  liveNotice,
  liveStartedAt,
  liveSummary,
  liveTranscript,
  liveUsage,
  resetLiveState,
} from "./liveState";

const READY: MockOptions = {
  preferences: { live_enabled: true, live_consented_version: LIVE_CONSENT_VERSION },
  live: { keys: ["gemini"] },
};

let mock: MockIpc;
let restoreIpc: (() => void) | undefined;
let restoreAudio: (() => void) | undefined;

function setup(options: MockOptions = READY, audio?: LiveAudio) {
  mock = createMockIpc(options);
  restoreIpc = setIpc(mock);
  const fake = fakeAudio();
  restoreAudio = setLiveAudio(audio ?? fake.audio);
  return fake;
}

beforeEach(() => resetLiveState());

afterEach(async () => {
  await stopLive();
  restoreIpc?.();
  restoreAudio?.();
  restoreIpc = restoreAudio = undefined;
  resetLiveState();
});

describe("startLive", () => {
  it("opens the session with the saved provider, wires audio both ways and fills the transcript", async () => {
    const fake = setup();
    await startLive("interview");

    const start = mock.calls.find((c) => c.name === "liveStart");
    expect(start?.args).toEqual(["gemini", "interview"]);
    expect(liveActive.value).toBe(true);
    expect(liveStartedAt.value).not.toBeNull();
    // No saved microphone: the option is absent, not undefined.
    expect(fake.opts()).toMatchObject({ inputSampleRate: 16000 });
    expect(fake.opts() && "deviceId" in fake.opts()!).toBe(false);

    // The microphone's frames go to the backend under the session id.
    fake.opts()!.onFrame(new Uint8Array([1, 2]));
    await vi.waitFor(() => expect(mock.liveSim.frames()).toBe(1));

    await vi.waitFor(() => expect(liveUsage.value.input).toBe(1200));
    expect(liveTranscript.value.map((t) => [t.role, t.text])).toEqual([
      ["user", "Hello, how are you today?"],
      ["model", "I am well, thank you. What did you do this morning?"],
    ]);
    expect(fake.pushed).toEqual(["AAAAAA=="]);
    await vi.waitFor(() => expect(liveUsage.value).toEqual({ input: 1200, output: 800 }));
  });

  it("adds up OpenAI's per-reply usage for the session", async () => {
    setup({
      preferences: { ...READY.preferences, live_provider: "openai" },
      live: { keys: ["openai"] },
    });
    await startLive("conversation");
    await vi.waitFor(() => expect(liveUsage.value).toEqual({ input: 1200, output: 800 }));
    mock.liveSim.emit({ kind: "usage", input_tokens: 100, output_tokens: null });
    expect(liveUsage.value).toEqual({ input: 1300, output: 800 });
  });

  it("passes the saved microphone to the capture", async () => {
    const fake = setup({ ...READY, preferences: { ...READY.preferences, mic_device_id: "usb-mic" } });
    await startLive("conversation");
    expect(fake.opts()?.deviceId).toBe("usb-mic");
  });

  it("uses the OpenAI rate when OpenAI is the saved provider", async () => {
    const fake = setup({
      preferences: { ...READY.preferences, live_provider: "openai" },
      live: { keys: ["openai"] },
    });
    await startLive("conversation");
    expect(fake.opts()?.inputSampleRate).toBe(24000);
  });

  it("a refusal shows a plain message, opens no microphone and leaves nothing active", async () => {
    const fake = setup({ ...READY, live: { keys: [] } });
    await startLive("conversation");
    expect(liveError.value).toBe("Add your API key in Settings before you start.");
    expect(liveActive.value).toBe(false);
    expect(fake.log).toEqual(["player.close"]);
  });

  it("with the real audio seam and no microphone, the session fails cleanly", async () => {
    mock = createMockIpc(READY);
    restoreIpc = setIpc(mock);
    // The default seam. jsdom has no media devices, so capture cannot start.
    await startLive("conversation");
    expect(liveError.value).toMatch(/^Microphone unavailable/);
    expect(liveActive.value).toBe(false);
  });

  it("a blocked microphone stops the session it just opened", async () => {
    const audio: LiveAudio = {
      createPlayer: fakeAudio().audio.createPlayer,
      startCapture: () => Promise.reject(Object.assign(new Error("denied"), { name: "NotAllowedError" })),
    };
    setup(READY, audio);
    await startLive("conversation");
    expect(mock.calls.map((c) => c.name)).toContain("liveStop");
    expect(liveActive.value).toBe(false);
    expect(liveError.value).toMatch(/Microphone access was blocked/);
    expect(liveSummary.value?.reason).toBe("error");
  });

  it("drops a second start while one runs", async () => {
    setup();
    await startLive("conversation");
    await startLive("interview");
    expect(mock.calls.filter((c) => c.name === "liveStart")).toHaveLength(1);
    expect(liveError.value).toBeNull();
  });
});

describe("stopLive", () => {
  it("stops the microphone first, then the session, and leaves a summary", async () => {
    const fake = setup();
    await startLive("conversation");
    await vi.waitFor(() => expect(liveTranscript.value.length).toBe(2));
    const sessionId = mock.liveSim.sessionId()!;
    const realStop = mock.liveStop.bind(mock);
    mock.liveStop = (id) => {
      fake.log.push("liveStop");
      return realStop(id);
    };
    await stopLive();

    // No audio may leave while the stop is in flight.
    expect(fake.log.indexOf("capture.stop")).toBeGreaterThanOrEqual(0);
    expect(fake.log.indexOf("capture.stop")).toBeLessThan(fake.log.indexOf("liveStop"));
    expect(mock.calls.find((c) => c.name === "liveStop")?.args).toEqual([sessionId]);
    expect(liveActive.value).toBe(false);
    expect(liveStartedAt.value).toBeNull();
    expect(liveSummary.value).toMatchObject({ reason: "user", provider: "gemini", yourTurns: 1, replies: 1 });
    expect(fake.log).toContain("player.close");
    // Stopping twice is harmless.
    await stopLive();
    expect(mock.calls.filter((c) => c.name === "liveStop")).toHaveLength(1);
  });

  it("does nothing with no session", async () => {
    setup();
    await stopLive();
    expect(mock.calls).toEqual([]);
  });
});

describe("provider events", () => {
  it("a cap end closes the session with its reason and releases the microphone", async () => {
    const fake = setup({ ...READY, live: { keys: ["gemini"], script: [] } });
    const announced: string[] = [];
    const off = setLiveAnnouncer((m) => announced.push(m));
    await startLive("conversation");
    mock.liveSim.emit({ kind: "ended", reason: "cap" });
    await vi.waitFor(() => expect(liveActive.value).toBe(false));
    expect(liveSummary.value?.reason).toBe("cap");
    await vi.waitFor(() => expect(fake.log).toContain("capture.stop"));
    expect(announced[announced.length - 1]).toBe("Live session ended. The session reached your time cap.");
    off();
  });

  it("a warning is a notice, an error is an error, and neither ends the session", async () => {
    setup({ ...READY, live: { keys: ["gemini"], script: [] } });
    await startLive("conversation");
    mock.liveSim.emit({ kind: "warning", remaining_secs: 60 });
    expect(liveNotice.value).toMatch(/About a minute left/);
    mock.liveSim.emit({ kind: "error", code: "quota", message: "resource exhausted" });
    expect(liveError.value).toBe(
      "Your provider account is out of quota or rate limited. Try again later. (resource exhausted)",
    );
    expect(liveActive.value).toBe(true);
  });

  it("an interruption flushes the player and closes the open reply", async () => {
    const fake = setup({ ...READY, live: { keys: ["gemini"], script: [] } });
    await startLive("conversation");
    mock.liveSim.emit({ kind: "model_text", text: "Let me tell you", done: false });
    expect(liveTranscript.value[0]?.open).toBe(true);
    mock.liveSim.emit({ kind: "interrupted" });
    expect(fake.log).toContain("flush");
    expect(liveTranscript.value[0]?.open).toBe(false);
  });

  it("turning live conversation off in Settings ends the running session", async () => {
    setup({ ...READY, live: { keys: ["gemini"], script: [] } });
    await startLive("conversation");
    await mock.setPreferences({ ...(await mock.getPreferences()), live_enabled: false });
    await vi.waitFor(() => expect(liveActive.value).toBe(false));
    expect(liveSummary.value?.reason).toBe("disabled");
  });

  it("a session that ends before the start call returns never shows as active", async () => {
    setup({ ...READY, live: { keys: ["gemini"], script: [] } });
    const realStart = mock.liveStart.bind(mock);
    mock.liveStart = async (provider, scenario, onEvent) => {
      const started = await realStart(provider, scenario, onEvent);
      onEvent({ kind: "ended", reason: "provider" });
      return started;
    };
    await startLive("conversation");
    expect(liveActive.value).toBe(false);
    expect(liveSummary.value?.reason).toBe("provider");
  });
});

describe("interruptLive", () => {
  it("drops the rest of the interrupted reply, and plays the next one", async () => {
    const fake = setup({ ...READY, live: { keys: ["gemini"], script: [] } });
    await startLive("conversation");
    const pushed = () => fake.pushed.length;
    // No real provider answers an Interrupt with `interrupted`; the reply just
    // keeps arriving. (The mock does, so it is overridden here.)
    mock.liveInterrupt = async () => {};
    mock.liveSim.emit({ kind: "audio", pcm16_base64: "AAEC" });
    await interruptLive();
    mock.liveSim.emit({ kind: "audio", pcm16_base64: "AAEC" });
    expect(pushed()).toBe(1);
    mock.liveSim.emit({ kind: "turn_done" });
    mock.liveSim.emit({ kind: "audio", pcm16_base64: "AAEC" });
    expect(pushed()).toBe(2);
    // Nothing is arriving: an interrupt here must not swallow the next reply.
    mock.liveSim.emit({ kind: "turn_done" });
    await interruptLive();
    mock.liveSim.emit({ kind: "audio", pcm16_base64: "AAEC" });
    expect(pushed()).toBe(3);
  });

  it("flushes locally and tells the backend", async () => {
    const fake = setup({ ...READY, live: { keys: ["gemini"], script: [] } });
    await startLive("conversation");
    await interruptLive();
    expect(fake.log).toContain("flush");
    expect(mock.calls.some((c) => c.name === "liveInterrupt")).toBe(true);
  });
});
