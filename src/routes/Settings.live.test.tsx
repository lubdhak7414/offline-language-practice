import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/preact";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { setLiveAudio } from "../app/liveAudio";
import { startLive, stopLive } from "../app/liveSession";
import { liveEnabled, resetLiveState } from "../app/liveState";
import { setIpc } from "../ipc/commands";
import { createMockIpc, type MockIpc, type MockOptions } from "../ipc/mock";
import type { Preferences } from "../ipc/types";
import { DEFAULT_LIVE_MODEL, LIVE_CONSENT_VERSION } from "../lib/live";
import { expectNoA11yViolations } from "../test/axe";
import { fakeLiveAudio } from "../test/fakeLiveAudio";
import { Settings } from "./Settings";

let restoreIpc: (() => void) | undefined;
let mock: MockIpc;

function mount(options: MockOptions = {}) {
  mock = createMockIpc(options);
  restoreIpc = setIpc(mock);
  return render(<Settings announce={() => {}} />);
}

const section = async () =>
  (await screen.findByRole("heading", { name: "Live conversation (online)" })).closest("section") as HTMLElement;

const lastSaved = () => {
  const saves = mock.calls.filter((c) => c.name === "setPreferences");
  return saves[saves.length - 1]?.args[0] as Preferences;
};

beforeEach(() => {
  liveEnabled.value = false;
  resetLiveState();
});

afterEach(async () => {
  await stopLive();
  cleanup();
  restoreIpc?.();
  restoreIpc = undefined;
  liveEnabled.value = false;
  resetLiveState();
  document.documentElement.removeAttribute("data-theme");
});

describe("Settings: live conversation", () => {
  it("is off by default and shows no provider controls, key fields or consent text", async () => {
    mount();
    const s = within(await section());
    const toggle = s.getByRole("checkbox", { name: "Turn on live conversation" }) as HTMLInputElement;
    expect(toggle.checked).toBe(false);
    expect(s.queryByLabelText("Provider")).toBeNull();
    expect(s.queryByLabelText(/API key/)).toBeNull();
    expect(s.queryByText(/does not score your pronunciation/)).toBeNull();
  });

  it("makes no live call at all until it is turned on, and never tests a key on render", async () => {
    mount();
    await section();
    expect(mock.calls.filter((c) => c.name.startsWith("live"))).toEqual([]);

    fireEvent.click(screen.getByRole("checkbox", { name: "Turn on live conversation" }));
    await screen.findByLabelText("Provider");
    await waitFor(() => expect(mock.calls.some((c) => c.name === "liveStatus")).toBe(true));
    expect(mock.calls.some((c) => c.name === "liveTestKey")).toBe(false);
    expect(lastSaved().live_enabled).toBe(true);
    // The nav and the route follow the saved value.
    expect(liveEnabled.value).toBe(true);
  });

  it("turning it on shows the consent text, and accepting writes the version", async () => {
    mount({ preferences: { live_enabled: true } });
    const s = within(await section());
    expect(await s.findByText(/Under Google's free tier, Google may use the content/)).toBeInTheDocument();
    expect(s.getByText(/does not score your pronunciation; Practice does that on this computer/)).toBeInTheDocument();
    expect(s.getByText(/provider bills you directly/)).toBeInTheDocument();
    fireEvent.click(s.getByRole("button", { name: "I understand and accept" }));
    await waitFor(() => expect(lastSaved().live_consented_version).toBe(LIVE_CONSENT_VERSION));
    expect(await s.findByText("You accepted this notice.")).toBeInTheDocument();

    fireEvent.click(s.getByRole("button", { name: "Withdraw" }));
    await waitFor(() => expect(lastSaved().live_consented_version).toBe(0));
  });

  it("saving a key calls liveSetKey and clears the key text from the page", async () => {
    const user = userEvent.setup();
    mount({ preferences: { live_enabled: true } });
    const s = within(await section());
    const input = (await s.findByLabelText("Google Gemini API key")) as HTMLInputElement;
    expect(input.type).toBe("password");
    await waitFor(() => expect(s.getAllByText("No key")).toHaveLength(2));

    const save = s.getAllByRole("button", { name: "Save key" })[0] as HTMLElement;
    expect(save).toBeDisabled();
    await user.type(input, "  AIza-secret-key  ");
    await user.click(save);

    await waitFor(() =>
      expect(mock.calls.find((c) => c.name === "liveSetKey")?.args).toEqual(["gemini", "AIza-secret-key"]),
    );
    await waitFor(() => expect(input.value).toBe(""));
    expect(document.body.innerHTML).not.toContain("AIza-secret-key");
    expect(await s.findByText("Key saved in your system keychain")).toBeInTheDocument();
  });

  it("says when a key lasts this session only", async () => {
    mount({ preferences: { live_enabled: true }, live: { keys: ["openai"], keychain: false } });
    const s = within(await section());
    expect(
      await s.findByText("Key kept for this session only, because no keychain is available"),
    ).toBeInTheDocument();
  });

  it("Remove key clears it, and Test key runs only on click", async () => {
    const user = userEvent.setup();
    mount({ preferences: { live_enabled: true, live_consented_version: LIVE_CONSENT_VERSION }, live: { keys: ["gemini"], testResult: { ok: false, code: "auth" } } });
    const s = within(await section());
    await s.findByText("Key saved in your system keychain");
    expect(mock.calls.some((c) => c.name === "liveTestKey")).toBe(false);

    await user.click(s.getAllByRole("button", { name: "Test key" })[0] as HTMLElement);
    expect(await s.findByText(/did not accept your API key/)).toBeInTheDocument();
    expect(mock.calls.filter((c) => c.name === "liveTestKey")).toHaveLength(1);

    await user.click(s.getAllByRole("button", { name: "Remove key" })[0] as HTMLElement);
    await waitFor(() => expect(s.getAllByText("No key")).toHaveLength(2));
    expect(mock.calls.some((c) => c.name === "liveClearKey")).toBe(true);
  });

  it("a passing test says the provider accepted the key", async () => {
    const user = userEvent.setup();
    mount({ preferences: { live_enabled: true, live_consented_version: LIVE_CONSENT_VERSION }, live: { keys: ["gemini"] } });
    const s = within(await section());
    await s.findByText("Key saved in your system keychain");
    await user.click(s.getAllByRole("button", { name: "Test key" })[0] as HTMLElement);
    expect(await s.findByText("Google Gemini accepted this key.")).toBeInTheDocument();
  });

  it("moving to OpenAI swaps a default model for the other provider's, and keeps a custom one", async () => {
    mount({ preferences: { live_enabled: true } });
    const s = within(await section());
    const provider = (await s.findByLabelText("Provider")) as HTMLSelectElement;
    fireEvent.change(provider, { target: { value: "openai" } });
    await waitFor(() => expect(lastSaved()).toMatchObject({ live_provider: "openai", live_model: "gpt-realtime-2.1" }));

    cleanup();
    restoreIpc?.();
    mount({ preferences: { live_enabled: true, live_model: "my-custom-model" } });
    const again = within(await section());
    fireEvent.change(await again.findByLabelText("Provider"), { target: { value: "openai" } });
    await waitFor(() => expect(lastSaved()).toMatchObject({ live_provider: "openai", live_model: "my-custom-model" }));
  });

  it("saves a valid model id on change and refuses an invalid one", async () => {
    mount({ preferences: { live_enabled: true } });
    const s = within(await section());
    const model = (await s.findByLabelText("Model")) as HTMLInputElement;
    expect(model.value).toBe(DEFAULT_LIVE_MODEL);

    fireEvent.input(model, { target: { value: "bad model!" } });
    fireEvent.change(model, { target: { value: "bad model!" } });
    expect(await s.findByText(/Use letters, digits, dots, dashes and underscores/)).toBeInTheDocument();
    expect(model.value).toBe(DEFAULT_LIVE_MODEL);
    expect(mock.calls.some((c) => c.name === "setPreferences")).toBe(false);

    fireEvent.input(model, { target: { value: "gemini-next" } });
    fireEvent.change(model, { target: { value: "gemini-next" } });
    await waitFor(() => expect(lastSaved().live_model).toBe("gemini-next"));
    await waitFor(() => expect(s.queryByText(/Use letters, digits/)).toBeNull());
  });

  it("saves the session cap, and shows the clamped value the backend stored", async () => {
    mount({ preferences: { live_enabled: true } });
    const s = within(await section());
    const cap = (await s.findByLabelText(/Longest session/)) as HTMLInputElement;
    expect(cap.value).toBe("10");
    fireEvent.input(cap, { target: { value: "99" } });
    fireEvent.change(cap, { target: { value: "99" } });
    await waitFor(() => expect(cap.value).toBe("30"));
    expect(lastSaved().live_max_minutes).toBe(99);
  });

  it("explains the spend limit", async () => {
    mount({ preferences: { live_enabled: true } });
    const s = within(await section());
    expect(await s.findByText(/provider bills you for the time a session runs/)).toBeInTheDocument();
  });

  it("turning it off while a session runs ends the session", async () => {
    const restoreAudio = setLiveAudio(fakeLiveAudio().audio);
    try {
      mount({
        preferences: { live_enabled: true, live_consented_version: LIVE_CONSENT_VERSION },
        live: { keys: ["gemini"], script: [] },
      });
      const s = within(await section());
      await s.findByLabelText("Provider");
      await startLive("conversation");
      expect(mock.liveSim.sessionId()).not.toBeNull();
      fireEvent.click(s.getByRole("checkbox", { name: "Turn on live conversation" }));
      await waitFor(() => expect(mock.liveSim.sessionId()).toBeNull());
      expect(liveEnabled.value).toBe(false);
    } finally {
      restoreAudio();
    }
  });

  it("the Updates copy no longer claims models are the only network use", async () => {
    mount();
    await section();
    expect(screen.queryByText(/only goes online to download the speech models/)).toBeNull();
    expect(screen.getByText(/for live conversation if you turn that on/)).toBeInTheDocument();
  });

  it("has no violations off, on without consent, and on with a key", async () => {
    for (const options of [
      {},
      { preferences: { live_enabled: true } },
      { preferences: { live_enabled: true, live_consented_version: LIVE_CONSENT_VERSION }, live: { keys: ["gemini" as const] } },
    ] satisfies MockOptions[]) {
      const { container, unmount } = mount(options);
      const s = within(await section());
      if (options.preferences) await s.findByLabelText("Provider");
      if ("live" in options) await s.findByText("Key saved in your system keychain");
      await expectNoA11yViolations(container);
      unmount();
      restoreIpc?.();
    }
  });
});
