import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { createLivePlayer, START_LEAD_S } from "./livePlayer";
import { bytesToBase64, pcm16ToBytes } from "../lib/audio/pcm";

/** A fake AudioContext that records every scheduled source. */
function installFakes() {
  const sources: FakeSource[] = [];
  const ctxs: FakeContext[] = [];

  class FakeSource {
    buffer: FakeBuffer | null = null;
    onended: (() => void) | null = null;
    startedAt: number | null = null;
    stopped = 0;
    disconnected = 0;
    connect() {}
    disconnect() {
      this.disconnected++;
    }
    start(when: number) {
      this.startedAt = when;
    }
    stop() {
      this.stopped++;
    }
  }
  class FakeBuffer {
    data: Float32Array;
    constructor(
      public length: number,
      public sampleRate: number,
    ) {
      this.data = new Float32Array(length);
    }
    get duration() {
      return this.length / this.sampleRate;
    }
    copyToChannel(src: Float32Array) {
      this.data.set(src);
    }
  }
  class FakeContext {
    currentTime = 0;
    state: "running" | "suspended" = "running";
    destination = {};
    resumed = 0;
    closed = 0;
    constructor(public options?: { sampleRate?: number }) {
      ctxs.push(this);
    }
    createBuffer(_channels: number, length: number, sampleRate: number) {
      return new FakeBuffer(length, sampleRate);
    }
    createBufferSource() {
      const s = new FakeSource();
      sources.push(s);
      return s;
    }
    async resume() {
      this.resumed++;
      this.state = "running";
    }
    async close() {
      this.closed++;
    }
  }
  vi.stubGlobal("AudioContext", FakeContext);
  return { sources, ctxs };
}

/** A chunk of `n` samples, each equal to `v`, as base64 PCM16. */
function chunk(n: number, v = 1000): string {
  return bytesToBase64(pcm16ToBytes(new Int16Array(n).fill(v)));
}

describe("createLivePlayer", () => {
  beforeEach(() => vi.stubGlobal("AudioContext", undefined));
  afterEach(() => vi.unstubAllGlobals());

  it("makes no audio context until there is something to play", () => {
    const fake = installFakes();
    const p = createLivePlayer();
    p.flush();
    expect(fake.ctxs).toHaveLength(0);
  });

  it("plays at 24 kHz and converts PCM16 to float", () => {
    const fake = installFakes();
    const p = createLivePlayer();
    p.push(chunk(480, 16384));
    expect(fake.ctxs[0]?.options).toEqual({ sampleRate: 24000 });
    const buf = fake.sources[0]?.buffer as unknown as { sampleRate: number; length: number; data: Float32Array };
    expect(buf.sampleRate).toBe(24000);
    expect(buf.length).toBe(480);
    expect(buf.data[0]).toBeCloseTo(0.5, 6);
  });

  it("starts the first chunk slightly ahead of now", () => {
    const fake = installFakes();
    const p = createLivePlayer();
    p.push(chunk(2400));
    expect(fake.sources[0]?.startedAt).toBeCloseTo(START_LEAD_S, 9);
  });

  it("schedules chunks back to back with no gap or overlap", () => {
    const fake = installFakes();
    const p = createLivePlayer();
    p.push(chunk(2400)); // 100 ms
    p.push(chunk(1200)); // 50 ms
    p.push(chunk(4800)); // 200 ms
    const starts = fake.sources.map((s) => s.startedAt as number);
    expect(starts[0]).toBeCloseTo(START_LEAD_S, 9);
    expect(starts[1]).toBeCloseTo(START_LEAD_S + 0.1, 9);
    expect(starts[2]).toBeCloseTo(START_LEAD_S + 0.15, 9);
  });

  it("keeps the schedule while the clock advances inside the queue", () => {
    const fake = installFakes();
    const p = createLivePlayer();
    p.push(chunk(2400));
    (fake.ctxs[0] as { currentTime: number }).currentTime = 0.05;
    p.push(chunk(2400));
    expect(fake.sources[1]?.startedAt).toBeCloseTo(START_LEAD_S + 0.1, 9);
  });

  it("restarts ahead of now after an underrun instead of scheduling in the past", () => {
    const fake = installFakes();
    const p = createLivePlayer();
    p.push(chunk(2400));
    (fake.ctxs[0] as { currentTime: number }).currentTime = 5;
    p.push(chunk(2400));
    expect(fake.sources[1]?.startedAt).toBeCloseTo(5 + START_LEAD_S, 9);
  });

  it("flush stops every scheduled source and resets the schedule", () => {
    const fake = installFakes();
    const p = createLivePlayer();
    p.push(chunk(2400));
    p.push(chunk(2400));
    p.push(chunk(2400));
    (fake.ctxs[0] as { currentTime: number }).currentTime = 0.02;
    p.flush();
    expect(fake.sources.map((s) => s.stopped)).toEqual([1, 1, 1]);
    p.push(chunk(2400));
    // Fresh cursor: ahead of now, not at the old queue's end (0.33 s).
    expect(fake.sources[3]?.startedAt).toBeCloseTo(0.02 + START_LEAD_S, 9);
  });

  it("flush ignores sources that already ended and survives stop() throwing", () => {
    const fake = installFakes();
    const p = createLivePlayer();
    p.push(chunk(100));
    p.push(chunk(100));
    const [first, second] = fake.sources;
    first?.onended?.(); // finished naturally
    (second as unknown as { stop(): void }).stop = () => {
      throw new Error("InvalidStateError");
    };
    expect(() => p.flush()).not.toThrow();
    expect(first?.stopped).toBe(0);
  });

  it("flushing an idle player is a no-op", () => {
    const fake = installFakes();
    const p = createLivePlayer();
    p.push(chunk(100));
    fake.sources[0]?.onended?.();
    p.flush();
    expect(fake.sources[0]?.stopped).toBe(0);
  });

  it("resumes a suspended context", () => {
    const fake = installFakes();
    const p = createLivePlayer();
    p.push(chunk(100));
    const ctx = fake.ctxs[0] as unknown as { state: string; resumed: number };
    ctx.state = "suspended";
    p.push(chunk(100));
    expect(ctx.resumed).toBe(1);
  });

  it("joins an odd trailing byte to the next chunk", () => {
    const fake = installFakes();
    const p = createLivePlayer();
    const bytes = pcm16ToBytes(new Int16Array([1000, 2000, 3000]));
    p.push(bytesToBase64(bytes.subarray(0, 3))); // one sample plus half of the next
    p.push(bytesToBase64(bytes.subarray(3)));
    const lengths = fake.sources.map((s) => (s.buffer as unknown as { length: number }).length);
    expect(lengths).toEqual([1, 2]);
    const second = fake.sources[1]?.buffer as unknown as { data: Float32Array };
    expect(second.data[0]).toBeCloseTo(2000 / 32768, 6);
  });

  it("ignores empty and invalid chunks without making a context", () => {
    const fake = installFakes();
    const p = createLivePlayer();
    p.push("");
    p.push("***not base64***");
    expect(fake.sources).toHaveLength(0);
    expect(fake.ctxs).toHaveLength(0);
  });

  it("close flushes, closes the context once, and ignores later pushes", async () => {
    const fake = installFakes();
    const p = createLivePlayer();
    p.push(chunk(2400));
    await p.close();
    await p.close();
    expect(fake.sources[0]?.stopped).toBe(1);
    expect((fake.ctxs[0] as unknown as { closed: number }).closed).toBe(1);
    p.push(chunk(2400));
    expect(fake.sources).toHaveLength(1);
    expect(fake.ctxs).toHaveLength(1);
  });
});
