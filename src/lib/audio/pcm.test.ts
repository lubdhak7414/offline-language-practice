import { describe, expect, it } from "vitest";

import {
  base64ToBytes,
  bytesToBase64,
  bytesToPcm16,
  floatToPcm16,
  FrameSplitter,
  pcm16ToBytes,
  pcm16ToFloat,
  StreamResampler,
} from "./pcm";

function sine(frames: number, rate: number, hz: number, offset = 0): Float32Array {
  const out = new Float32Array(frames);
  for (let i = 0; i < frames; i++) out[i] = 0.5 * Math.sin((2 * Math.PI * hz * (i + offset)) / rate);
  return out;
}

function concat(parts: Float32Array[]): Float32Array {
  const out = new Float32Array(parts.reduce((n, p) => n + p.length, 0));
  let o = 0;
  for (const p of parts) {
    out.set(p, o);
    o += p.length;
  }
  return out;
}

describe("floatToPcm16", () => {
  it("maps the ends to +-32767 and clamps beyond", () => {
    const out = floatToPcm16(new Float32Array([1, -1, 2, -3, 0]));
    expect(Array.from(out)).toEqual([32767, -32767, 32767, -32767, 0]);
  });

  it("rounds with Math.round: 0.5 -> 16384 (16383.5 rounds up), -0.5 -> -16383", () => {
    const out = floatToPcm16(new Float32Array([0.5, -0.5]));
    expect(Array.from(out)).toEqual([16384, -16383]);
  });

  it("turns NaN into silence and keeps the length", () => {
    const out = floatToPcm16(new Float32Array([NaN, 0.25]));
    expect(out).toHaveLength(2);
    expect(out[0]).toBe(0);
    expect(out[1]).toBe(8192);
  });

  it("round trips through pcm16ToFloat within one step", () => {
    const src = sine(500, 16000, 440);
    const back = pcm16ToFloat(floatToPcm16(src));
    for (let i = 0; i < src.length; i++) expect(Math.abs((back[i] as number) - (src[i] as number))).toBeLessThan(1 / 16000);
  });
});

describe("pcm16 bytes", () => {
  it("is little-endian and a copy", () => {
    const s = new Int16Array([1, -2, 0x1234]);
    const b = pcm16ToBytes(s);
    expect(Array.from(b)).toEqual([0x01, 0x00, 0xfe, 0xff, 0x34, 0x12]);
    s[0] = 99;
    expect(b[0]).toBe(1);
  });

  it("respects a subarray's offset", () => {
    const whole = new Int16Array([7, 8, 9, 10]);
    expect(Array.from(pcm16ToBytes(whole.subarray(1, 3)))).toEqual([8, 0, 9, 0]);
  });

  it("round trips and ignores a trailing odd byte", () => {
    const s = new Int16Array([0, 1, -1, 32767, -32768]);
    expect(Array.from(bytesToPcm16(pcm16ToBytes(s)))).toEqual(Array.from(s));
    expect(Array.from(bytesToPcm16(new Uint8Array([1, 0, 9])))).toEqual([1]);
  });

  it("reads from a byte view that does not start at an even offset", () => {
    const buf = new Uint8Array([0xff, 1, 0, 2, 0]);
    expect(Array.from(bytesToPcm16(buf.subarray(1)))).toEqual([1, 2]);
  });
});

describe("base64", () => {
  it.each([0, 1, 2, 3, 4, 4096, 100_000])("round trips %i bytes", (len) => {
    const bytes = new Uint8Array(len);
    for (let i = 0; i < len; i++) bytes[i] = (i * 31 + 7) & 0xff;
    const text = bytesToBase64(bytes);
    expect(Array.from(base64ToBytes(text))).toEqual(Array.from(bytes));
  });

  it("matches known vectors", () => {
    expect(bytesToBase64(new Uint8Array([]))).toBe("");
    expect(bytesToBase64(new Uint8Array([102]))).toBe("Zg==");
    expect(bytesToBase64(new Uint8Array([102, 111]))).toBe("Zm8=");
    expect(bytesToBase64(new Uint8Array([102, 111, 111]))).toBe("Zm9v");
    expect(Array.from(base64ToBytes("Zm9vYg=="))).toEqual([102, 111, 111, 98]);
  });

  it("pads only at the very end of a large input (no per-slice padding)", () => {
    const bytes = new Uint8Array(0x8000 * 2).fill(0xff);
    const text = bytesToBase64(bytes);
    expect(text.indexOf("=")).toBe(text.length - 2);
    expect(Array.from(base64ToBytes(text).subarray(0, 4))).toEqual([255, 255, 255, 255]);
    expect(base64ToBytes(text)).toHaveLength(bytes.length);
  });
});

describe("StreamResampler", () => {
  it("rejects invalid rates", () => {
    expect(() => new StreamResampler(0, 16000)).toThrow(RangeError);
    expect(() => new StreamResampler(48000, NaN)).toThrow(RangeError);
  });

  it("passes through when the rates match", () => {
    const r = new StreamResampler(16000, 16000);
    const chunk = new Float32Array([0.1, 0.2, 0.3]);
    expect(Array.from(r.push(chunk))).toEqual(Array.from(chunk));
    expect(r.flush()).toHaveLength(0);
  });

  it("48000 -> 16000 over 1000 chunks of 480 gives exactly 160000 frames", () => {
    const r = new StreamResampler(48000, 16000);
    let total = 0;
    for (let i = 0; i < 1000; i++) total += r.push(sine(480, 48000, 300, i * 480)).length;
    total += r.flush().length;
    expect(Math.abs(total - 160000)).toBeLessThanOrEqual(1);
  });

  it("16000 -> 24000 over 1000 chunks of 160 gives 240000 frames (+-1)", () => {
    const r = new StreamResampler(16000, 24000);
    let total = 0;
    for (let i = 0; i < 1000; i++) total += r.push(sine(160, 16000, 300, i * 160)).length;
    total += r.flush().length;
    expect(Math.abs(total - 240000)).toBeLessThanOrEqual(1);
  });

  it("44100 -> 16000 does not drift over a long stream", () => {
    const r = new StreamResampler(44100, 16000);
    let total = 0;
    const chunk = new Float32Array(441); // 10 ms
    for (let i = 0; i < 6000; i++) total += r.push(chunk).length; // 60 s
    total += r.flush().length;
    expect(Math.abs(total - 960000)).toBeLessThanOrEqual(1);
  });

  it.each([
    [48000, 16000],
    [16000, 24000],
    [44100, 16000],
    [48000, 24000],
  ])("chunked output equals one-shot output (%i -> %i)", (from, to) => {
    const whole = sine(from, from, 440);
    const oneShot = new StreamResampler(from, to);
    const expected = concat([oneShot.push(whole), oneShot.flush()]);
    for (const size of [1, 7, 128, 480, 1000]) {
      const r = new StreamResampler(from, to);
      const parts: Float32Array[] = [];
      for (let o = 0; o < whole.length; o += size) parts.push(r.push(whole.subarray(o, o + size)));
      parts.push(r.flush());
      const got = concat(parts);
      expect(Math.abs(got.length - expected.length)).toBeLessThanOrEqual(1);
      const n = Math.min(got.length, expected.length);
      for (let i = 0; i < n; i++) expect(Math.abs((got[i] as number) - (expected[i] as number))).toBeLessThan(1e-6);
    }
  });

  it("interpolates linearly, including across a chunk boundary", () => {
    // 1 kHz -> 2 kHz doubles the rate: midpoints are inserted.
    const r = new StreamResampler(1000, 2000);
    const a = r.push(new Float32Array([0, 1]));
    const b = r.push(new Float32Array([3, 3]));
    const tail = r.flush();
    expect(Array.from(concat([a, b, tail]))).toEqual([0, 0.5, 1, 2, 3, 3, 3, 3]);
  });

  it("starts at the first sample and tracks a ramp", () => {
    const ramp = Float32Array.from({ length: 480 }, (_, i) => i / 480);
    const r = new StreamResampler(48000, 16000);
    const out = r.push(ramp);
    expect(out[0]).toBe(0);
    for (let i = 0; i < out.length; i++) expect(out[i]).toBeCloseTo((3 * i) / 480, 6);
  });

  it("keeps a 440 Hz tone at 440 Hz and about the same amplitude", () => {
    const r = new StreamResampler(48000, 16000);
    const out = concat([r.push(sine(48000, 48000, 440)), r.flush()]);
    let crossings = 0;
    let peak = 0;
    for (let i = 1; i < out.length; i++) {
      if ((out[i - 1] as number) < 0 && (out[i] as number) >= 0) crossings++;
      peak = Math.max(peak, Math.abs(out[i] as number));
    }
    expect(Math.abs(crossings - 440)).toBeLessThanOrEqual(1);
    expect(peak).toBeGreaterThan(0.49);
    expect(peak).toBeLessThanOrEqual(0.5 + 1e-6);
  });

  it("handles empty chunks and a flush with nothing pushed", () => {
    const r = new StreamResampler(48000, 16000);
    expect(r.push(new Float32Array(0))).toHaveLength(0);
    expect(r.flush()).toHaveLength(0);
  });

  it("holds the last sample for the pending tail on flush, then resets", () => {
    const r = new StreamResampler(1000, 3000); // 3 outputs per input
    const out = r.push(new Float32Array([1, 4]));
    // Positions 0, 1/3, 2/3 interpolate between the two samples.
    expect(out).toHaveLength(3);
    // The last sample (position 1) and the two after it are the held tail:
    // two input samples at 3x make six outputs in all.
    const tail = r.flush();
    expect(Array.from(tail)).toEqual([4, 4, 4]);
    // Reusable after a flush: starts from scratch.
    expect(r.push(new Float32Array([5, 5]))[0]).toBe(5);
  });
});

describe("FrameSplitter", () => {
  it("defaults to 20 ms frames: 320 at 16 kHz, 480 at 24 kHz", () => {
    expect(new FrameSplitter(16000).frameSize).toBe(320);
    expect(new FrameSplitter(24000).frameSize).toBe(480);
  });

  it("splits 100 ms at 16 kHz into five 320-sample frames", () => {
    const s = new FrameSplitter(16000, 20);
    const frames = s.push(new Int16Array(1600).map((_, i) => i));
    expect(frames).toHaveLength(5);
    for (const f of frames) expect(f).toHaveLength(320);
    expect(frames[1]?.[0]).toBe(320);
    expect(s.pendingSamples).toBe(0);
  });

  it("keeps a partial frame until the next push, preserving order", () => {
    const s = new FrameSplitter(16000, 20);
    expect(s.push(new Int16Array(100).fill(1))).toHaveLength(0);
    expect(s.pendingSamples).toBe(100);
    const frames = s.push(new Int16Array(300).fill(2));
    expect(frames).toHaveLength(1);
    expect(frames[0]?.[99]).toBe(1);
    expect(frames[0]?.[100]).toBe(2);
    expect(s.pendingSamples).toBe(80);
  });

  it("emits several frames at once for a big push and returns no aliasing", () => {
    const s = new FrameSplitter(16000, 20);
    const input = new Int16Array(960).fill(3);
    const frames = s.push(input);
    expect(frames).toHaveLength(3);
    input.fill(0);
    expect(frames[0]?.[0]).toBe(3);
  });

  it("honours other frame lengths and reset", () => {
    const s = new FrameSplitter(24000, 100);
    expect(s.frameSize).toBe(2400);
    s.push(new Int16Array(10));
    s.reset();
    expect(s.pendingSamples).toBe(0);
  });

  it("rejects an impossible frame size", () => {
    expect(() => new FrameSplitter(16000, 0)).toThrow(RangeError);
  });
});
