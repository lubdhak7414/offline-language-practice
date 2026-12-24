/**
 * Gapless playback of the live model's voice: 24 kHz mono PCM16 chunks,
 * base64-encoded, arriving over the session channel.
 *
 * This is the one place audio does not go through `createClipPlayer`: that
 * plays whole WAV blobs through an `<audio>` element and cannot play a stream.
 * Here each chunk becomes an `AudioBufferSourceNode` scheduled to start
 * exactly where the previous one ends. `flush()` is for barge-in: it stops
 * everything queued and forgets the schedule, so the next chunk starts fresh.
 *
 * Tested against faked Web Audio only; not heard on a real output device.
 */
import { base64ToBytes, bytesToPcm16, LIVE_OUTPUT_SAMPLE_RATE, pcm16ToFloat } from "../lib/audio/pcm";

export type LivePlayer = {
  /** Queue one chunk (base64 PCM16 little-endian, 24 kHz mono). Bad input is dropped. */
  push(pcm16Base64: string): void;
  /** Stop all queued and playing audio now (the `interrupted` event). */
  flush(): void;
  /** Flush, release the audio context. Further pushes are ignored. */
  close(): Promise<void>;
};

/**
 * Head start given to the first chunk after silence (or after a flush), so
 * the start time is not already in the past by the time the browser schedules
 * it. Later chunks are scheduled back to back and need none.
 */
export const START_LEAD_S = 0.03;

export function createLivePlayer(): LivePlayer {
  let ctx: AudioContext | null = null;
  let closed = false;
  /** When the last scheduled chunk ends, in the context's clock. 0 = idle. */
  let cursor = 0;
  /** A trailing odd byte from the previous chunk, joined to the next. */
  let leftover: Uint8Array | null = null;
  const live = new Set<AudioBufferSourceNode>();

  function context(): AudioContext {
    if (!ctx) {
      ctx = new AudioContext({ sampleRate: LIVE_OUTPUT_SAMPLE_RATE });
    }
    // A context made outside a user gesture starts suspended; resume is a
    // no-op when it is already running.
    if (ctx.state === "suspended") void ctx.resume().catch(() => {});
    return ctx;
  }

  function stopSource(src: AudioBufferSourceNode) {
    src.onended = null;
    try {
      src.stop();
    } catch {
      // Already ended or never started: nothing to stop.
    }
    try {
      src.disconnect();
    } catch {
      // Already disconnected.
    }
  }

  function flush() {
    for (const src of live) stopSource(src);
    live.clear();
    cursor = 0;
    leftover = null;
  }

  return {
    push(pcm16Base64) {
      if (closed) return;
      let bytes: Uint8Array;
      try {
        bytes = base64ToBytes(pcm16Base64);
      } catch {
        return;
      }
      if (leftover) {
        const joined = new Uint8Array(leftover.length + bytes.length);
        joined.set(leftover, 0);
        joined.set(bytes, leftover.length);
        bytes = joined;
        leftover = null;
      }
      if (bytes.length % 2 === 1) {
        leftover = bytes.slice(bytes.length - 1);
        bytes = bytes.subarray(0, bytes.length - 1);
      }
      if (bytes.length === 0) return;

      const samples = pcm16ToFloat(bytesToPcm16(bytes));
      const c = context();
      const buffer = c.createBuffer(1, samples.length, LIVE_OUTPUT_SAMPLE_RATE);
      buffer.copyToChannel(samples, 0);
      const src = c.createBufferSource();
      src.buffer = buffer;
      src.connect(c.destination);
      // Back to back when audio is queued; after an underrun (the cursor has
      // passed) or a flush, restart a little ahead of now.
      const startAt = Math.max(cursor, c.currentTime + START_LEAD_S);
      src.onended = () => {
        live.delete(src);
        src.disconnect();
      };
      live.add(src);
      src.start(startAt);
      cursor = startAt + buffer.duration;
    },

    flush,

    async close() {
      if (closed) return;
      flush();
      closed = true;
      const closing = ctx;
      ctx = null;
      await closing?.close().catch(() => {});
    },
  };
}
