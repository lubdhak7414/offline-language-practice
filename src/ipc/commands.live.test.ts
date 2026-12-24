import { beforeEach, describe, expect, it, vi } from "vitest";

// The real Tauri host is absent here; what matters is the exact `invoke`
// call each live wrapper makes, because the Rust commands are registered
// under these names and read these argument keys.
const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({
  invoke,
  Channel: class {
    onmessage: (m: unknown) => void = () => {};
  },
}));

import { tauriIpc } from "./commands";
import type { LiveEvent } from "./types";

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});

describe("live commands call invoke as the Rust side registers them", () => {
  it("live_status takes no arguments", async () => {
    await tauriIpc.liveStatus();
    expect(invoke).toHaveBeenCalledWith("live_status", {});
  });

  it("live_set_key, live_clear_key and live_test_key pass provider (and key)", async () => {
    await tauriIpc.liveSetKey("gemini", "k-123");
    await tauriIpc.liveClearKey("openai");
    await tauriIpc.liveTestKey("gemini");
    expect(invoke.mock.calls).toEqual([
      ["live_set_key", { provider: "gemini", key: "k-123" }],
      ["live_clear_key", { provider: "openai" }],
      ["live_test_key", { provider: "gemini" }],
    ]);
  });

  it("live_start sends provider, scenario and a channel that carries events", async () => {
    const started = { session_id: "s1", input_sample_rate: 16000, output_sample_rate: 24000 };
    invoke.mockResolvedValue(started);
    const seen: LiveEvent[] = [];
    await expect(tauriIpc.liveStart("gemini", "interview", (e) => seen.push(e))).resolves.toEqual(started);
    const [name, args] = invoke.mock.calls[0] as [string, { provider: string; scenario: string; channel: { onmessage: (e: LiveEvent) => void } }];
    expect(name).toBe("live_start");
    expect(args.provider).toBe("gemini");
    expect(args.scenario).toBe("interview");
    expect(Object.keys(args).sort()).toEqual(["channel", "provider", "scenario"]);
    args.channel.onmessage({ kind: "turn_done" });
    expect(seen).toEqual([{ kind: "turn_done" }]);
  });

  it("live_send_audio sends the bytes as the top-level body and the session in x-live-session", async () => {
    const pcm = new Uint8Array([1, 0, 255, 127]);
    await tauriIpc.liveSendAudio("s1", pcm);
    expect(invoke).toHaveBeenCalledTimes(1);
    const [name, body, options] = invoke.mock.calls[0] as [string, unknown, unknown];
    expect(name).toBe("live_send_audio");
    // Not wrapped in an object: a nested typed array would become a JSON number array.
    expect(body).toBe(pcm);
    expect(options).toEqual({ headers: { "x-live-session": "s1" } });
  });

  it("live_interrupt and live_stop pass sessionId", async () => {
    await tauriIpc.liveInterrupt("s1");
    await tauriIpc.liveStop("s1");
    expect(invoke.mock.calls).toEqual([
      ["live_interrupt", { sessionId: "s1" }],
      ["live_stop", { sessionId: "s1" }],
    ]);
  });
});
