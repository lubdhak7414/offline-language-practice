/**
 * Streaming microphone capture for the live conversation.
 *
 * Unlike `recorder.ts` nothing is kept: each block from the shared capture
 * graph is resampled from the device rate to `inputSampleRate`, converted to
 * 16-bit little-endian PCM and handed out in fixed frames (20 ms by default).
 * Frames are produced as audio arrives; the caller sends them straight on.
 *
 * Tested against faked Web Audio only; not exercised with a real microphone.
 */
import { startCaptureGraph, type CaptureGraph } from "./captureGraph";
import {
  DEFAULT_FRAME_MS,
  floatToPcm16,
  FrameSplitter,
  pcm16ToBytes,
  StreamResampler,
} from "../lib/audio/pcm";

export type LiveCaptureOptions = {
  /** A browser microphone id; empty or absent means the system default. */
  deviceId?: string;
  /** Rate `live_start` returned (16000 for Gemini, 24000 for OpenAI). */
  inputSampleRate: number;
  /** One call per frame: PCM16 little-endian mono at `inputSampleRate`. */
  onFrame(bytes: Uint8Array): void;
  /** Peak absolute amplitude of each captured block, for a level meter. */
  onLevel?(peak: number): void;
  /** Frame length, clamped to 20..100 ms. Default 20. */
  frameMs?: number;
};

export type LiveCapture = {
  /** Idempotent. After it resolves no further frame is delivered. */
  stop(): Promise<void>;
};

export const MIN_FRAME_MS = 20;
export const MAX_FRAME_MS = 100;

export async function startLiveCapture(opts: LiveCaptureOptions): Promise<LiveCapture> {
  const frameMs = Math.min(MAX_FRAME_MS, Math.max(MIN_FRAME_MS, opts.frameMs ?? DEFAULT_FRAME_MS));
  // Same constraints as the recorder. `ideal`, not `exact`: a device that
  // cannot do the rate still captures, and the resampler absorbs the
  // difference; a missing chosen microphone falls back to the default.
  const stream = await navigator.mediaDevices.getUserMedia({
    audio: {
      sampleRate: { ideal: opts.inputSampleRate },
      channelCount: { ideal: 1 },
      echoCancellation: true,
      ...(opts.deviceId ? { deviceId: { ideal: opts.deviceId } } : {}),
    },
  });
  let ctx: AudioContext | null = null;
  let graph: CaptureGraph | null = null;
  let stopped = false;

  function release() {
    graph?.detach();
    graph = null;
    stream.getTracks().forEach((t) => t.stop());
    const closing = ctx;
    ctx = null;
    return closing ? closing.close().catch(() => {}) : Promise.resolve();
  }

  try {
    // The context runs at the device rate, as the recorder's does; the
    // resampler does the conversion.
    ctx = new AudioContext();
    const resampler = new StreamResampler(ctx.sampleRate, opts.inputSampleRate);
    const splitter = new FrameSplitter(opts.inputSampleRate, frameMs);
    const push = (block: Float32Array) => {
      if (stopped) return;
      if (opts.onLevel) {
        let peak = 0;
        for (const v of block) peak = Math.max(peak, Math.abs(v));
        opts.onLevel(peak);
      }
      const pcm = floatToPcm16(resampler.push(block));
      for (const frame of splitter.push(pcm)) {
        if (stopped) return;
        opts.onFrame(pcm16ToBytes(frame));
      }
    };
    const started = await startCaptureGraph(ctx, stream, push, { cancelled: () => stopped });
    graph = started;
  } catch (e) {
    stopped = true;
    await release();
    throw e;
  }

  return {
    async stop() {
      if (stopped) return;
      stopped = true;
      await release();
    },
  };
}
