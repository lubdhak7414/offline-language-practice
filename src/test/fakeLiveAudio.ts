import type { LiveAudio, LiveCaptureOptions } from "../app/liveAudio";

/** A fake audio seam that records what the live session asked of it. */
export function fakeLiveAudio() {
  const log: string[] = [];
  const pushed: string[] = [];
  let captureOpts: LiveCaptureOptions | null = null;
  const audio: LiveAudio = {
    createPlayer: () => ({
      push: (b64) => {
        pushed.push(b64);
      },
      flush: () => {
        log.push("flush");
      },
      close: async () => {
        log.push("player.close");
      },
    }),
    startCapture: async (opts) => {
      captureOpts = opts;
      log.push("capture.start");
      return {
        stop: async () => {
          log.push("capture.stop");
        },
      };
    },
  };
  return { audio, log, pushed, opts: () => captureOpts };
}
