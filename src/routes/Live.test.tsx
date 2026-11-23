import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/preact";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { setLiveAudio } from "../app/liveAudio";
import { stopLive } from "../app/liveSession";
import { liveActive, liveEnabled, resetLiveState } from "../app/liveState";
import { setIpc } from "../ipc/commands";
import { createMockIpc, type MockIpc, type MockOptions } from "../ipc/mock";
import { LIVE_CONSENT_VERSION } from "../lib/live";
import { expectNoA11yViolations } from "../test/axe";
import { fakeLiveAudio } from "../test/fakeLiveAudio";
import { Live } from "./Live";

const READY: MockOptions = {
  preferences: { live_enabled: true, live_consented_version: LIVE_CONSENT_VERSION },
  live: { keys: ["gemini"] },
};

let restoreIpc: (() => void) | undefined;
let restoreAudio: (() => void) | undefined;
let mock: MockIpc;

function mount(options: MockOptions = READY) {
  mock = createMockIpc(options);
  restoreIpc = setIpc(mock);
  restoreAudio = setLiveAudio(fakeLiveAudio().audio);
  return render(<Live />);
}

beforeEach(() => {
  liveEnabled.value = true;
  resetLiveState();
  window.location.hash = "#/live";
});

afterEach(async () => {
  await stopLive();
  cleanup();
  restoreIpc?.();
  restoreAudio?.();
  restoreIpc = restoreAudio = undefined;
  liveEnabled.value = false;
  resetLiveState();
});

describe("Live: before a session", () => {
  it("says it is not pronunciation scoring", async () => {
    mount();
    expect(await screen.findByText(/does not score your pronunciation/)).toBeInTheDocument();
  });

  it("with no key, says so on this screen only and offers Settings", async () => {
    mount({ ...READY, live: { keys: [] } });
    expect(
      await screen.findByText("Add your Google Gemini API key in Settings before you start."),
    ).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Start session" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Open Settings" }));
    expect(window.location.hash).toBe("#/settings");
  });

  it("without consent, shows the notice instead of Start, and accepting saves the version", async () => {
    mount({ ...READY, preferences: { live_enabled: true } });
    expect(await screen.findByRole("heading", { name: "What live conversation shares" })).toBeInTheDocument();
    expect(screen.getByText(/Google may use the content to improve its products/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Start session" })).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "I understand and accept" }));
    expect(await screen.findByRole("button", { name: "Start session" })).toBeInTheDocument();
    expect((await mock.getPreferences()).live_consented_version).toBe(LIVE_CONSENT_VERSION);
  });

  it("when turned off, says so", async () => {
    mount({ ...READY, preferences: { live_enabled: false } });
    expect(await screen.findByText("Live conversation is turned off.")).toBeInTheDocument();
  });

  it("makes no network-reaching call just by opening", async () => {
    mount();
    await screen.findByRole("button", { name: "Start session" });
    expect(mock.calls.map((c) => c.name)).toEqual(["liveStatus"]);
  });

  it("has no violations when ready, with no key, unconsented and off", async () => {
    const states: MockOptions[] = [
      READY,
      { ...READY, live: { keys: [] } },
      { ...READY, preferences: { live_enabled: true } },
      { ...READY, preferences: { live_enabled: false } },
    ];
    for (const state of states) {
      const { container, unmount } = mount(state);
      await screen.findByRole("heading", { level: 1, name: "Live conversation" });
      await waitFor(() => expect(screen.queryByText("Loading…")).toBeNull());
      await expectNoA11yViolations(container);
      unmount();
      restoreIpc?.();
      restoreAudio?.();
    }
  });
});

describe("Live: a session", () => {
  it("Start sends the chosen scenario and renders the transcript as events arrive", async () => {
    mount();
    fireEvent.click(await screen.findByRole("radio", { name: /Job interview/ }));
    fireEvent.click(screen.getByRole("button", { name: "Start session" }));

    await waitFor(() => expect(liveActive.value).toBe(true));
    expect(mock.calls.find((c) => c.name === "liveStart")?.args).toEqual(["gemini", "interview"]);

    const list = await screen.findByRole("list", { name: "Transcript" });
    await waitFor(() => expect(within(list).getAllByRole("listitem")).toHaveLength(2));
    await waitFor(() =>
      expect(within(list).getAllByRole("listitem")[1]).toHaveTextContent(
        "Partner I am well, thank you. What did you do this morning?",
      ),
    );
    expect(within(list).getAllByRole("listitem")[0]).toHaveTextContent("You Hello, how are you today?");
  });

  it("shows the timer against the cap and a cost labelled as an estimate", async () => {
    mount();
    fireEvent.click(await screen.findByRole("button", { name: "Start session" }));
    expect(await screen.findByText(/Time 0:0\d of 10:00/)).toBeInTheDocument();
    expect(screen.getByText(/appears once the provider reports usage/)).toBeInTheDocument();
    // 1200 input tokens at $3 and 800 output tokens at $12 per million: $0.0132.
    expect(await screen.findByText(/Cost estimate: about \$0\.01\. This is a rough estimate/)).toBeInTheDocument();
    expect(screen.getByText(/Your provider's bill is the real figure/)).toBeInTheDocument();
  });

  it("a larger usage shows a dollar figure, still called an estimate", async () => {
    mount({ ...READY, live: { keys: ["gemini"], script: [] } });
    fireEvent.click(await screen.findByRole("button", { name: "Start session" }));
    await waitFor(() => expect(liveActive.value).toBe(true));
    act(() => mock.liveSim.emit({ kind: "usage", input_tokens: 400_000, output_tokens: 200_000 }));
    // 0.4 * 3 + 0.2 * 12 = 3.60
    expect(await screen.findByText(/Cost estimate: about \$3\.60\./)).toBeInTheDocument();
  });

  it("End session calls liveStop and shows the summary", async () => {
    mount();
    fireEvent.click(await screen.findByRole("button", { name: "Start session" }));
    await screen.findByRole("button", { name: "End session" });
    await waitFor(() => expect(screen.getAllByRole("listitem")).toHaveLength(2));
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "End session" }));
    });
    const id = (mock.calls.find((c) => c.name === "liveStop")?.args[0]) as string;
    expect(id).toMatch(/^live-session-/);

    const summary = await screen.findByRole("heading", { name: "Session summary" });
    const section = summary.closest("section") as HTMLElement;
    expect(section).toHaveTextContent("You ended the session.");
    expect(within(section).getByText("Your turns").nextElementSibling).toHaveTextContent("1");
    expect(within(section).getByText("Replies").nextElementSibling).toHaveTextContent("1");
    expect(screen.getByRole("button", { name: "Start session" })).toBeInTheDocument();
  });

  it("a refusal from the backend shows in the one alert on this screen", async () => {
    // Status says ready, but the key vanished before Start: the backend refuses.
    mount();
    await screen.findByRole("button", { name: "Start session" });
    await mock.liveClearKey("gemini");
    fireEvent.click(screen.getByRole("button", { name: "Start session" }));
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("Add your API key in Settings before you start.");
    expect(screen.getAllByRole("alert")).toHaveLength(1);
    expect(liveActive.value).toBe(false);
  });

  it("a second Start is refused by the backend while one runs", async () => {
    mount({ ...READY, live: { keys: ["gemini"], script: [] } });
    fireEvent.click(await screen.findByRole("button", { name: "Start session" }));
    await waitFor(() => expect(liveActive.value).toBe(true));
    await expect(mock.liveStart("gemini", "conversation", () => {})).rejects.toMatch(/^LIVE_BUSY: /);
    // And the UI offers no second Start while it runs.
    expect(screen.queryByRole("button", { name: "Start session" })).toBeNull();
  });

  it("the session keeps running when the screen is closed", async () => {
    const { unmount } = mount({ ...READY, live: { keys: ["gemini"], script: [] } });
    fireEvent.click(await screen.findByRole("button", { name: "Start session" }));
    await waitFor(() => expect(liveActive.value).toBe(true));
    unmount();
    expect(liveActive.value).toBe(true);
    expect(mock.calls.some((c) => c.name === "liveStop")).toBe(false);
  });

  it("a provider warning and error show without ending the session", async () => {
    mount({ ...READY, live: { keys: ["gemini"], script: [] } });
    fireEvent.click(await screen.findByRole("button", { name: "Start session" }));
    await waitFor(() => expect(liveActive.value).toBe(true));
    act(() => mock.liveSim.emit({ kind: "warning", remaining_secs: 60 }));
    expect(await screen.findByText(/About a minute left/)).toBeInTheDocument();
    act(() => mock.liveSim.emit({ kind: "error", code: "no_network", message: "" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Could not reach the provider.");
    expect(liveActive.value).toBe(true);
  });

  it("has no violations while running and after the summary", async () => {
    const { container } = mount();
    fireEvent.click(await screen.findByRole("button", { name: "Start session" }));
    await screen.findByRole("button", { name: "End session" });
    await waitFor(() => expect(screen.getAllByRole("listitem")).toHaveLength(2));
    await expectNoA11yViolations(container);

    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "End session" }));
    });
    await screen.findByRole("heading", { name: "Session summary" });
    await expectNoA11yViolations(container);
  });
});
