import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { WORKLET_WATCHDOG_MS } from "./captureGraph";
import { startLiveCapture } from "./liveCapture";
import { bytesToPcm16 } from "../lib/audio/pcm";

type Port = { onmessage: ((e: { data: Float32Array }) => void) | null };

/** Just enough Web Audio for the capture graph, with a configurable device rate. */
function installFakes(opts: { worklet: boolean; rate?: number }) {
  const ports: Port[] = [];
  const scripts: Array<{ onaudioprocess: ((e: unknown) => void) | null }> = [];
  const constraints: unknown[] = [];
  const state = { trackStops: 0, ctxClosed: 0, contexts: 0 };

  class FakeNode {
    connect() {}
    disconnect() {}
  }
  class FakeWorkletNode extends FakeNode {
    port: Port = { onmessage: null };
    constructor() {
      super();
      ports.push(this.port);
    }
  }
  class FakeContext {
    sampleRate = opts.rate ?? 16000;
    audioWorklet = opts.worklet ? { addModule: async () => {} } : undefined;
    destination = new FakeNode();
    constructor() {
      state.contexts++;
    }
    createMediaStreamSource() {
      return new FakeNode();
    }
    createGain() {
      return Object.assign(new FakeNode(), { gain: { value: 1 } });
    }
    createScriptProcessor() {
      const node = Object.assign(new FakeNode(), { onaudioprocess: null as ((e: unknown) => void) | null });
      scripts.push(node);
      return node;
    }
    async close() {
      state.ctxClosed++;
    }
  }
  vi.stubGlobal("AudioContext", FakeContext);
  vi.stubGlobal("AudioWorkletNode", FakeWorkletNode);
  vi.stubGlobal("navigator", {
    mediaDevices: {
      getUserMedia: async (c: unknown) => {
        constraints.push(c);
        return {
          getTracks: () => [
            {
              stop() {
                state.trackStops++;
              },
            },
          ],
        };
      },
    },
  });
  URL.createObjectURL = () => "blob:fake";
  URL.revokeObjectURL = () => {};
  return { ports, scripts, constraints, state };
}

describe("startLiveCapture", () => {
  beforeEach(() => vi.spyOn(console, "warn").mockImplementation(() => {}));
  afterEach(() => vi.unstubAllGlobals());

  it("asks for the recorder's constraints at the session's input rate", async () => {
    const fake = installFakes({ worklet: true });
    const cap = await startLiveCapture({ inputSampleRate: 24000, onFrame() {} });
    await cap.stop();
    expect(fake.constraints[0]).toEqual({
      audio: {
        sampleRate: { ideal: 24000 },
        channelCount: { ideal: 1 },
        echoCancellation: true,
      },
    });
  });

  it("asks for the chosen microphone as ideal, and omits it when empty", async () => {
    const fake = installFakes({ worklet: true });
    await (await startLiveCapture({ inputSampleRate: 16000, deviceId: "mic-42", onFrame() {} })).stop();
    await (await startLiveCapture({ inputSampleRate: 16000, deviceId: "", onFrame() {} })).stop();
    const audio = fake.constraints.map((c) => (c as { audio: Record<string, unknown> }).audio);
    expect(audio[0]?.deviceId).toEqual({ ideal: "mic-42" });
    expect(audio[1]).not.toHaveProperty("deviceId");
  });

  it("delivers 20 ms PCM16 frames at the input rate when the device rate matches", async () => {
    const fake = installFakes({ worklet: true, rate: 16000 });
    const frames: Uint8Array[] = [];
    const cap = await startLiveCapture({ inputSampleRate: 16000, onFrame: (b) => frames.push(b) });
    const block = new Float32Array(128).fill(0.5);
    // 320 samples per frame: 128 + 128 is short, a third block completes it.
    fake.ports[0]?.onmessage?.({ data: block });
    fake.ports[0]?.onmessage?.({ data: block });
    expect(frames).toHaveLength(0);
    fake.ports[0]?.onmessage?.({ data: block });
    expect(frames).toHaveLength(1);
    const frame = frames[0] as Uint8Array;
    expect(frame.byteLength).toBe(320 * 2);
    const pcm = bytesToPcm16(frame);
    expect(pcm[0]).toBe(16384);
    expect(pcm[319]).toBe(16384);
    await cap.stop();
  });

  it("resamples from the device rate: 48 kHz in, 16 kHz frames out", async () => {
    const fake = installFakes({ worklet: true, rate: 48000 });
    const frames: Uint8Array[] = [];
    const cap = await startLiveCapture({ inputSampleRate: 16000, onFrame: (b) => frames.push(b) });
    // 100 ms at 48 kHz in 128-sample blocks.
    let fed = 0;
    while (fed < 4800) {
      fake.ports[0]?.onmessage?.({ data: new Float32Array(128).fill(-0.25) });
      fed += 128;
    }
    // 5120 samples in = 1706 out = five 320-sample frames, 106 held back.
    expect(frames).toHaveLength(5);
    for (const f of frames) expect(f.byteLength).toBe(640);
    expect(bytesToPcm16(frames[0] as Uint8Array)[10]).toBe(-8192);
    await cap.stop();
  });

  it("emits several frames at once for a big ScriptProcessor block", async () => {
    const fake = installFakes({ worklet: false, rate: 16000 });
    const frames: Uint8Array[] = [];
    const cap = await startLiveCapture({ inputSampleRate: 16000, onFrame: (b) => frames.push(b) });
    fake.scripts[0]?.onaudioprocess?.({ inputBuffer: { getChannelData: () => new Float32Array(4096).fill(0.1) } });
    expect(frames).toHaveLength(12); // 4096 / 320
    await cap.stop();
  });

  it("honours frameMs and clamps it to 20..100", async () => {
    const fake = installFakes({ worklet: true, rate: 16000 });
    const sizes: number[] = [];
    const a = await startLiveCapture({ inputSampleRate: 16000, frameMs: 100, onFrame: (b) => sizes.push(b.byteLength) });
    fake.ports[0]?.onmessage?.({ data: new Float32Array(1600) });
    await a.stop();
    const b = await startLiveCapture({ inputSampleRate: 16000, frameMs: 5, onFrame: (x) => sizes.push(x.byteLength) });
    fake.ports[1]?.onmessage?.({ data: new Float32Array(320) });
    await b.stop();
    expect(sizes).toEqual([3200, 640]);
  });

  it("reports a peak level per block", async () => {
    const fake = installFakes({ worklet: true });
    const levels: number[] = [];
    const cap = await startLiveCapture({ inputSampleRate: 16000, onFrame() {}, onLevel: (p) => levels.push(p) });
    fake.ports[0]?.onmessage?.({ data: new Float32Array([0.1, -0.5, 0.2]) });
    fake.ports[0]?.onmessage?.({ data: new Float32Array([0.05]) });
    expect(levels).toHaveLength(2);
    expect(levels[0]).toBeCloseTo(0.5, 5);
    expect(levels[1]).toBeCloseTo(0.05, 5);
    await cap.stop();
  });

  it("releases the tracks and closes the context on stop, once, and delivers nothing after", async () => {
    const fake = installFakes({ worklet: true });
    const frames: Uint8Array[] = [];
    const levels: number[] = [];
    const cap = await startLiveCapture({
      inputSampleRate: 16000,
      onFrame: (b) => frames.push(b),
      onLevel: (p) => levels.push(p),
    });
    await cap.stop();
    expect(fake.state.trackStops).toBe(1);
    expect(fake.state.ctxClosed).toBe(1);
    await cap.stop();
    expect(fake.state.trackStops).toBe(1);
    expect(fake.state.ctxClosed).toBe(1);
    fake.ports[0]?.onmessage?.({ data: new Float32Array(640).fill(0.3) });
    expect(frames).toHaveLength(0);
    expect(levels).toHaveLength(0);
  });

  it("stops delivering frames mid-block when stopped from onFrame", async () => {
    const fake = installFakes({ worklet: false, rate: 16000 });
    let count = 0;
    let handle: { stop(): Promise<void> } | null = null;
    handle = await startLiveCapture({
      inputSampleRate: 16000,
      onFrame: () => {
        count++;
        void handle?.stop();
      },
    });
    fake.scripts[0]?.onaudioprocess?.({ inputBuffer: { getChannelData: () => new Float32Array(4096) } });
    expect(count).toBe(1);
  });

  it("switches to the ScriptProcessor when the worklet delivers nothing, and still frames audio", async () => {
    vi.useFakeTimers();
    try {
      const fake = installFakes({ worklet: true, rate: 16000 });
      const frames: Uint8Array[] = [];
      const cap = await startLiveCapture({ inputSampleRate: 16000, onFrame: (b) => frames.push(b) });
      await vi.advanceTimersByTimeAsync(WORKLET_WATCHDOG_MS + 10);
      expect(fake.scripts).toHaveLength(1);
      fake.scripts[0]?.onaudioprocess?.({ inputBuffer: { getChannelData: () => new Float32Array(320) } });
      expect(frames).toHaveLength(1);
      await cap.stop();
    } finally {
      vi.useRealTimers();
    }
  });

  it("does not switch away from a delivering worklet", async () => {
    vi.useFakeTimers();
    try {
      const fake = installFakes({ worklet: true });
      const cap = await startLiveCapture({ inputSampleRate: 16000, onFrame() {} });
      fake.ports[0]?.onmessage?.({ data: new Float32Array(10) });
      await vi.advanceTimersByTimeAsync(WORKLET_WATCHDOG_MS + 10);
      expect(fake.scripts).toHaveLength(0);
      await cap.stop();
    } finally {
      vi.useRealTimers();
    }
  });

  it("does not leave the microphone open when setup fails", async () => {
    const fake = installFakes({ worklet: true });
    vi.stubGlobal(
      "AudioContext",
      class {
        constructor() {
          throw new Error("no audio");
        }
      },
    );
    await expect(startLiveCapture({ inputSampleRate: 16000, onFrame() {} })).rejects.toThrow("no audio");
    expect(fake.state.trackStops).toBe(1);
  });

  it("passes a refused microphone through and opens no context", async () => {
    const fake = installFakes({ worklet: true });
    vi.stubGlobal("navigator", {
      mediaDevices: {
        getUserMedia: async () => {
          throw new DOMException("denied", "NotAllowedError");
        },
      },
    });
    await expect(startLiveCapture({ inputSampleRate: 16000, onFrame() {} })).rejects.toMatchObject({
      name: "NotAllowedError",
    });
    expect(fake.state.contexts).toBe(0);
  });
});
