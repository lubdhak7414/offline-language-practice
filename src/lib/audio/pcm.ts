/**
 * Pure PCM helpers for the live conversation: float <-> 16-bit conversion,
 * base64, a streaming resampler and a fixed-size frame splitter. No Web Audio
 * and no DOM beyond `btoa`/`atob`, so everything here runs under plain vitest.
 *
 * `resample.ts` is untouched on purpose: it renders a whole buffer through
 * `OfflineAudioContext` to exactly 16 kHz and is the recorder's contract.
 */

/** Sample rate the model returns audio at, for both providers. */
export const LIVE_OUTPUT_SAMPLE_RATE = 24000;

/** Default frame length sent to the backend. */
export const DEFAULT_FRAME_MS = 20;

/**
 * Float samples in [-1, 1] to signed 16-bit. Values are clamped, scaled by
 * 32767 (so 1.0 -> 32767 and -1.0 -> -32767, symmetric) and rounded with
 * `Math.round`, which rounds halves toward +infinity: 0.5 -> 16384 (16383.5),
 * -0.5 -> -16383. NaN becomes 0.
 */
export function floatToPcm16(input: Float32Array): Int16Array {
  const out = new Int16Array(input.length);
  for (let i = 0; i < input.length; i++) {
    const v = input[i] as number;
    if (Number.isNaN(v)) continue;
    const clamped = v > 1 ? 1 : v < -1 ? -1 : v;
    out[i] = Math.round(clamped * 32767);
  }
  return out;
}

/** Signed 16-bit to float in [-1, 1] (divides by 32768, so -32768 -> -1). */
export function pcm16ToFloat(input: Int16Array): Float32Array<ArrayBuffer> {
  const out = new Float32Array(input.length);
  for (let i = 0; i < input.length; i++) out[i] = (input[i] as number) / 32768;
  return out;
}

const HOST_IS_LITTLE_ENDIAN = new Uint8Array(new Uint16Array([1]).buffer)[0] === 1;

/**
 * Little-endian bytes of the samples, as a fresh array (not a view of the
 * input). The wire format is little-endian regardless of the host.
 */
export function pcm16ToBytes(samples: Int16Array): Uint8Array {
  const bytes = new Uint8Array(samples.length * 2);
  if (HOST_IS_LITTLE_ENDIAN) {
    bytes.set(new Uint8Array(samples.buffer, samples.byteOffset, samples.byteLength));
    return bytes;
  }
  const view = new DataView(bytes.buffer);
  for (let i = 0; i < samples.length; i++) view.setInt16(i * 2, samples[i] as number, true);
  return bytes;
}

/** Inverse of `pcm16ToBytes`. A trailing odd byte is ignored. */
export function bytesToPcm16(bytes: Uint8Array): Int16Array {
  const n = bytes.length >> 1;
  const out = new Int16Array(n);
  const view = new DataView(bytes.buffer, bytes.byteOffset, n * 2);
  for (let i = 0; i < n; i++) out[i] = view.getInt16(i * 2, true);
  return out;
}

// Slice size for building the binary string: a spread or apply of a large
// array overflows the argument limit.
const B64_SLICE = 0x8000;

export function bytesToBase64(bytes: Uint8Array): string {
  let binary = "";
  for (let i = 0; i < bytes.length; i += B64_SLICE) {
    binary += String.fromCharCode.apply(
      null,
      bytes.subarray(i, i + B64_SLICE) as unknown as number[],
    );
  }
  return btoa(binary);
}

export function base64ToBytes(s: string): Uint8Array {
  const binary = atob(s);
  const out = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) out[i] = binary.charCodeAt(i);
  return out;
}

/**
 * Streaming mono resampler, linear interpolation.
 *
 * Stateful across chunks: output sample `k` sits at input position
 * `k * fromRate / toRate`, computed from integer counters rather than by
 * accumulating a float step, so there is no drift however long the stream runs
 * and chunking never changes the result (chunked output equals one-shot
 * output exactly). The last sample of each chunk is kept so the interval that
 * straddles a chunk boundary is interpolated, not skipped.
 *
 * Quality limit: linear interpolation has no anti-alias filter. Going down
 * (48 kHz to 16 kHz) folds energy above 8 kHz back into the band; for speech
 * going to a speech model that is acceptable, and the browser's microphone
 * path usually band-limits already. Going up (16 kHz to 24 kHz) leaves mild
 * imaging. The first version accepts this; upgrade (windowed sinc) only if a
 * real-microphone check hears artefacts.
 */
export class StreamResampler {
  readonly fromRate: number;
  readonly toRate: number;
  /** Output samples produced so far. */
  private produced = 0;
  /** Input samples consumed so far (global index of the next chunk's first). */
  private consumed = 0;
  private last = 0;
  private started = false;

  constructor(fromRate: number, toRate: number) {
    if (!Number.isFinite(fromRate) || fromRate <= 0 || !Number.isFinite(toRate) || toRate <= 0) {
      throw new RangeError(`invalid sample rates: ${fromRate} -> ${toRate}`);
    }
    this.fromRate = fromRate;
    this.toRate = toRate;
  }

  push(chunk: Float32Array): Float32Array {
    if (chunk.length === 0) return new Float32Array(0);
    if (this.fromRate === this.toRate) return chunk;
    const n = chunk.length;
    const base = this.consumed;
    const out: number[] = [];
    // Output k needs input positions i and i+1 with i = floor(pos); both must
    // exist, so i <= (global last index) - 1 where the last index is base+n-1.
    for (;;) {
      const pos = (this.produced * this.fromRate) / this.toRate;
      const i = Math.floor(pos);
      if (i > base + n - 2) break;
      const f = pos - i;
      const rel = i - base;
      const a = rel < 0 ? this.last : (chunk[rel] as number);
      const b = chunk[rel + 1] as number;
      out.push(f === 0 ? a : a + (b - a) * f);
      this.produced++;
    }
    this.last = chunk[n - 1] as number;
    this.consumed += n;
    this.started = true;
    return Float32Array.from(out);
  }

  /**
   * End of stream. Emits the outputs that fall between the final input sample
   * and the position of a next sample that will never arrive, holding the last
   * value, then resets for reuse.
   */
  flush(): Float32Array {
    const out: number[] = [];
    if (this.started && this.fromRate !== this.toRate) {
      for (;;) {
        const pos = (this.produced * this.fromRate) / this.toRate;
        if (pos >= this.consumed) break;
        out.push(this.last);
        this.produced++;
      }
    }
    this.produced = 0;
    this.consumed = 0;
    this.last = 0;
    this.started = false;
    return Float32Array.from(out);
  }
}

/**
 * Cuts a sample stream into equal frames and keeps the remainder until the
 * next push. 20 ms is 320 samples at 16 kHz and 480 at 24 kHz.
 */
export class FrameSplitter {
  readonly frameSize: number;
  private pending: Int16Array = new Int16Array(0);

  constructor(sampleRate: number, frameMs: number = DEFAULT_FRAME_MS) {
    const size = Math.round((sampleRate * frameMs) / 1000);
    if (!Number.isFinite(size) || size < 1) {
      throw new RangeError(`invalid frame size: ${sampleRate} Hz, ${frameMs} ms`);
    }
    this.frameSize = size;
  }

  /** Complete frames available after adding `samples`, in order. */
  push(samples: Int16Array): Int16Array[] {
    let data = samples;
    if (this.pending.length > 0) {
      data = new Int16Array(this.pending.length + samples.length);
      data.set(this.pending, 0);
      data.set(samples, this.pending.length);
    }
    const frames: Int16Array[] = [];
    let offset = 0;
    while (data.length - offset >= this.frameSize) {
      frames.push(data.slice(offset, offset + this.frameSize));
      offset += this.frameSize;
    }
    this.pending = data.slice(offset);
    return frames;
  }

  /** Samples held back, waiting for a full frame. */
  get pendingSamples(): number {
    return this.pending.length;
  }

  /** Drops the held-back samples. */
  reset(): void {
    this.pending = new Int16Array(0);
  }
}
