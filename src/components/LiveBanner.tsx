import { stopLive } from "../app/liveSession";

/**
 * Visible on every route while a live session runs, so audio never leaves
 * the device without a way to see it and stop it from wherever you are.
 *
 * A labelled region, deliberately not `role="status"` or `role="log"`: the
 * app has one toast region and one log, and start and stop are announced
 * through the toast instead.
 */
export function LiveBanner() {
  return (
    <div class="live-banner" role="region" aria-label="Live session">
      <span>Live: audio is leaving this device.</span>
      <button type="button" onClick={() => void stopLive()}>
        Stop
      </button>
    </div>
  );
}
