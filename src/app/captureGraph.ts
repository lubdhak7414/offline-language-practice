/**
 * The microphone capture graph, shared by the practice recorder and the live
 * conversation capture.
 *
 * Capture runs in an AudioWorklet: ScriptProcessorNode is deprecated and does
 * its work on the main thread, where a busy render can drop audio. The
 * processor is loaded from a blob URL (the CSP allows `blob:` for workers) and
 * posts each 128-frame block to the page. Where a worklet cannot be had the
 * graph falls back to the ScriptProcessor, so an older WebView still captures.
 *
 * Tested through `recorder.test.ts` and `liveCapture.test.ts` against faked
 * Web Audio only; not exercised with a real microphone.
 */

const WORKLET_SOURCE = `
class OlpCapture extends AudioWorkletProcessor {
  process(inputs) {
    const channel = inputs[0] && inputs[0][0];
    if (channel) this.port.postMessage(channel.slice(0));
    return true;
  }
}
registerProcessor("olp-capture", OlpCapture);
`;

/** How long a worklet may stay silent before the ScriptProcessor takes over. */
export const WORKLET_WATCHDOG_MS = 1500;

type Capture = { node: AudioNode; detach(): void };

async function captureWithWorklet(
  ctx: AudioContext,
  push: (block: Float32Array) => void,
): Promise<Capture> {
  if (!ctx.audioWorklet) throw new Error("AudioWorklet is not available");
  const url = URL.createObjectURL(new Blob([WORKLET_SOURCE], { type: "text/javascript" }));
  try {
    await ctx.audioWorklet.addModule(url);
  } finally {
    URL.revokeObjectURL(url);
  }
  const node = new AudioWorkletNode(ctx, "olp-capture", { numberOfInputs: 1, numberOfOutputs: 1 });
  node.port.onmessage = (e: MessageEvent<Float32Array>) => push(e.data);
  return {
    node,
    detach() {
      node.port.onmessage = null;
    },
  };
}

function captureWithScriptProcessor(
  ctx: AudioContext,
  push: (block: Float32Array) => void,
): Capture {
  const node = ctx.createScriptProcessor(4096, 1, 1);
  node.onaudioprocess = (e) => push(new Float32Array(e.inputBuffer.getChannelData(0)));
  return {
    node,
    detach() {
      node.onaudioprocess = null;
    },
  };
}

export type CaptureGraph = {
  /** The node currently delivering audio (it changes if the watchdog fires). */
  readonly node: AudioNode;
  /** Stops delivery and disconnects every node. Safe to call twice. Does not
   *  stop the stream's tracks or close the context: the caller owns those. */
  detach(): void;
};

export type CaptureGraphOptions = {
  /** Checked once the worklet has loaded; true means the caller already tore
   *  the context down (a cancel during the load), so nothing is connected. */
  cancelled?: () => boolean;
};

/**
 * Builds source -> capture node -> silent gain -> destination and calls `push`
 * with each mono block of the context's sample rate. A ScriptProcessor only
 * runs while connected to the destination, but routing the mic to the speakers
 * would feed back, so it goes through a gain node set to zero.
 *
 * A worklet that loaded but never delivers audio would capture silence and
 * look like a broken microphone. Real ones deliver within a few milliseconds;
 * if none has by `WORKLET_WATCHDOG_MS`, the ScriptProcessor is swapped in.
 */
export async function startCaptureGraph(
  ctx: AudioContext,
  stream: MediaStream,
  push: (block: Float32Array) => void,
  options: CaptureGraphOptions = {},
): Promise<CaptureGraph> {
  const source = ctx.createMediaStreamSource(stream);
  let gotBlock = false;
  const counted = (data: Float32Array) => {
    gotBlock = true;
    push(data);
  };
  let capture: Capture;
  let viaWorklet = false;
  try {
    capture = await captureWithWorklet(ctx, counted);
    viaWorklet = true;
  } catch (e) {
    console.warn("AudioWorklet capture unavailable, using ScriptProcessor:", e);
    capture = captureWithScriptProcessor(ctx, counted);
  }
  if (options.cancelled?.()) {
    capture.detach();
    return { node: capture.node, detach() {} };
  }

  let node = capture.node;
  let detachCapture = capture.detach;
  let watchdog: ReturnType<typeof setTimeout> | null = null;
  let done = false;
  const sink = ctx.createGain();
  sink.gain.value = 0;
  source.connect(node);
  node.connect(sink);
  sink.connect(ctx.destination);

  if (viaWorklet) {
    watchdog = setTimeout(() => {
      watchdog = null;
      if (gotBlock || done) return;
      console.warn("AudioWorklet delivered no audio, switching to ScriptProcessor");
      detachCapture();
      node.disconnect();
      const fallback = captureWithScriptProcessor(ctx, counted);
      node = fallback.node;
      detachCapture = fallback.detach;
      source.connect(node);
      node.connect(sink);
    }, WORKLET_WATCHDOG_MS);
  }

  return {
    get node() {
      return node;
    },
    detach() {
      if (done) return;
      done = true;
      if (watchdog) clearTimeout(watchdog);
      watchdog = null;
      detachCapture();
      node.disconnect();
      source.disconnect();
      sink.disconnect();
    },
  };
}
