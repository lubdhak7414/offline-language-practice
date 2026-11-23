/**
 * The seam between the live session and the browser audio code.
 *
 * `liveCapture.ts` and `livePlayer.ts` (package C) are built separately. The
 * session talks to them only through this interface, so the UI and its tests
 * do not depend on Web Audio, and tests swap in a fake with `setLiveAudio`.
 *
 * INTEGRATION (when package C lands): replace the two `unavailable` bodies in
 * `defaultAudio` with
 *
 *   import { startLiveCapture } from "./liveCapture";
 *   import { createLivePlayer } from "./livePlayer";
 *   startCapture: (opts) => startLiveCapture(opts),
 *   createPlayer: () => createLivePlayer(),
 *
 * The signatures below are the ones the guide specifies for those modules, so
 * nothing else changes.
 */

export type LiveCaptureOptions = {
  /** A browser microphone id; omitted means the system default. */
  deviceId?: string;
  /** The rate `live_start` returned (16000 Gemini, 24000 OpenAI). */
  inputSampleRate: number;
  /** PCM16 little-endian bytes, 20 ms frames. */
  onFrame(bytes: Uint8Array): void;
  onLevel?(peak: number): void;
};

export type LiveCapture = { stop(): Promise<void> };

export type LivePlayer = {
  /** Base64 PCM16, 24 kHz mono. Played back to back. */
  push(pcm16Base64: string): void;
  /** Stop everything scheduled (the provider was interrupted). */
  flush(): void;
  close(): Promise<void>;
};

export type LiveAudio = {
  startCapture(opts: LiveCaptureOptions): Promise<LiveCapture>;
  createPlayer(): LivePlayer;
};

function unavailable(): never {
  throw new Error("Live audio is not available in this build.");
}

const defaultAudio: LiveAudio = {
  startCapture: () => Promise.reject(new Error("Live audio is not available in this build.")),
  createPlayer: unavailable,
};

let current: LiveAudio = defaultAudio;

export function liveAudio(): LiveAudio {
  return current;
}

/** Swap the audio implementation (tests). Returns a function that restores the previous one. */
export function setLiveAudio(next: LiveAudio): () => void {
  const prev = current;
  current = next;
  return () => {
    current = prev;
  };
}
