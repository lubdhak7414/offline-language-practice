import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/preact";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { setIpc } from "../ipc/commands";
import { createMockIpc, makeUpdate } from "../ipc/mock";
import { goPrefix } from "../lib/globalKeys";
import { LIVE_CONSENT_VERSION } from "../lib/live";
import { expectNoA11yViolations } from "../test/axe";
import { fakeLiveAudio } from "../test/fakeLiveAudio";
import { App } from "./App";
import { setLiveAudio } from "./liveAudio";
import { startLive, stopLive } from "./liveSession";
import { liveActive, liveEnabled, resetLiveState } from "./liveState";

let restore: (() => void) | undefined;

beforeEach(() => {
  liveEnabled.value = false;
  resetLiveState();
  window.location.hash = "#/practice";
  goPrefix.armed = false;
  restore = setIpc(createMockIpc());
});

afterEach(async () => {
  await stopLive();
  restore?.();
  restore = undefined;
  goPrefix.armed = false;
  liveEnabled.value = false;
  resetLiveState();
});

describe("App theme", () => {
  afterEach(() => document.documentElement.removeAttribute("data-theme"));

  it("applies the saved theme at launch, without visiting Settings", async () => {
    restore?.();
    restore = setIpc(createMockIpc({ preferences: { theme: "dark" } }));
    render(<App />);
    await waitFor(() => expect(document.documentElement.getAttribute("data-theme")).toBe("dark"));
  });

  it("leaves the system's choice alone when the theme is system", async () => {
    render(<App />);
    await screen.findByRole("navigation", { name: "Main" });
    expect(document.documentElement.hasAttribute("data-theme")).toBe(false);
  });
});

describe("App", () => {
  it("opens on onboarding when the database says it has never been run", async () => {
    // The whole point of the flag: a fresh install must not land on
    // Practice, where every button needs models that are not there yet.
    restore?.();
    restore = setIpc(createMockIpc({ preferences: { onboarded: false } }));
    render(<App />);
    expect(await screen.findByRole("heading", { name: "Welcome" })).toBeInTheDocument();
    expect(screen.queryByRole("navigation", { name: "Main" })).toBeNull();
  });

  it("opens on the app proper once onboarding has been completed", async () => {
    render(<App />);
    expect(
      await screen.findByRole("navigation", { name: "Main" }),
    ).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: "Welcome" })).toBeNull();
  });

  it("shows the shortcut sheet on ? and closes it on Escape", async () => {
    render(<App />);
    fireEvent.keyDown(document, { key: "?" });
    const sheet = await screen.findByRole("dialog", { name: "Keyboard shortcuts" });
    expect(sheet).toBeInTheDocument();
    expect(screen.getByText("Grade the card you are reviewing")).toBeInTheDocument();

    fireEvent.keyDown(document, { key: "Escape" });
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
  });

  it("navigates with the g prefix", async () => {
    render(<App />);
    await screen.findByRole("heading", { level: 1, name: "Practice" });
    fireEvent.keyDown(document, { key: "g" });
    fireEvent.keyDown(document, { key: "r" });
    expect(
      await screen.findByRole("heading", { level: 1, name: "Review" }),
    ).toBeInTheDocument();
    expect(goPrefix.armed).toBe(false);
  });

  it("drops the prefix when the destination is nonsense", async () => {
    render(<App />);
    await screen.findByRole("heading", { level: 1, name: "Practice" });
    fireEvent.keyDown(document, { key: "g" });
    fireEvent.keyDown(document, { key: "q" });
    expect(goPrefix.armed).toBe(false);
    expect(
      screen.getByRole("heading", { level: 1, name: "Practice" }),
    ).toBeInTheDocument();
  });

  describe("startup update check", () => {
    // Only timers are faked: promises must still settle for the mock to answer.
    beforeEach(() => vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] }));
    afterEach(() => vi.useRealTimers());

    it("never runs while the preference is off", async () => {
      // Guard test: this passes before the feature too, and must keep passing.
      restore?.();
      const mock = createMockIpc({ update: { available: makeUpdate() } });
      restore = setIpc(mock);
      render(<App />);
      await act(async () => {
        await vi.advanceTimersByTimeAsync(10_000);
      });
      expect(mock.calls.some((c) => c.name === "checkForUpdate")).toBe(false);
    });

    it("runs once, a few seconds after launch, and announces what it found", async () => {
      restore?.();
      const mock = createMockIpc({
        preferences: { check_updates: true },
        update: { available: makeUpdate() },
      });
      restore = setIpc(mock);
      render(<App />);
      await act(async () => {
        await vi.advanceTimersByTimeAsync(1_000);
      });
      expect(mock.calls.some((c) => c.name === "checkForUpdate")).toBe(false);
      await act(async () => {
        await vi.advanceTimersByTimeAsync(4_500);
      });
      expect(screen.getByRole("status")).toHaveTextContent(
        "Version 0.2.0 is available. Open Settings to install it.",
      );
      await act(async () => {
        await vi.advanceTimersByTimeAsync(30_000);
      });
      const checks = mock.calls.filter((c) => c.name === "checkForUpdate");
      expect(checks.map((c) => c.args)).toEqual([["startup"]]);
    });
  });

  it("keeps exactly one toast region for the whole app", async () => {
    render(<App />);
    await screen.findByRole("heading", { level: 1, name: "Practice" });
    expect(screen.getAllByRole("status")).toHaveLength(1);
  });
});

describe("App live conversation", () => {
  const LIVE_ON = { live_enabled: true, live_consented_version: LIVE_CONSENT_VERSION };

  it("has no Live nav item while live conversation is off", async () => {
    render(<App />);
    await screen.findByRole("navigation", { name: "Main" });
    expect(screen.queryByRole("button", { name: "Live" })).toBeNull();
  });

  it("shows the Live nav item once it is turned on", async () => {
    restore?.();
    restore = setIpc(createMockIpc({ preferences: LIVE_ON }));
    render(<App />);
    expect(await screen.findByRole("button", { name: "Live" })).toBeInTheDocument();
  });

  it("sends #/live back to Practice while it is off", async () => {
    window.location.hash = "#/live";
    render(<App />);
    expect(await screen.findByRole("heading", { level: 1, name: "Practice" })).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: "Live conversation" })).toBeNull();
    expect(window.location.hash).toBe("#/practice");
  });

  it("g then l goes to Live only when it is on", async () => {
    render(<App />);
    await screen.findByRole("heading", { level: 1, name: "Practice" });
    fireEvent.keyDown(document, { key: "g" });
    fireEvent.keyDown(document, { key: "l" });
    expect(screen.getByRole("heading", { level: 1, name: "Practice" })).toBeInTheDocument();

    cleanup();
    restore?.();
    restore = setIpc(createMockIpc({ preferences: LIVE_ON }));
    render(<App />);
    await screen.findByRole("button", { name: "Live" });
    fireEvent.keyDown(document, { key: "g" });
    fireEvent.keyDown(document, { key: "l" });
    expect(await screen.findByRole("heading", { level: 1, name: "Live conversation" })).toBeInTheDocument();
  });

  it("shows the banner on every route while a session runs, and Stop ends it", async () => {
    restore?.();
    const mock = createMockIpc({ preferences: LIVE_ON, live: { keys: ["gemini"], script: [] } });
    restore = setIpc(mock);
    const restoreAudio = setLiveAudio(fakeLiveAudio().audio);
    try {
      render(<App />);
      await screen.findByRole("button", { name: "Live" });
      expect(screen.queryByRole("region", { name: "Live session" })).toBeNull();

      await act(async () => {
        await startLive("conversation");
      });
      expect(liveActive.value).toBe(true);

      for (const name of ["Practice", "Review", "Decks", "Progress", "Settings", "Live"]) {
        fireEvent.click(screen.getByRole("button", { name }));
        const banner = await screen.findByRole("region", { name: "Live session" });
        expect(banner).toHaveTextContent("Live: audio is leaving this device.");
      }
      // One toast region still: the banner is a region, not a status.
      expect(screen.getAllByRole("status")).toHaveLength(1);

      fireEvent.click(screen.getByRole("button", { name: "Settings" }));
      const banner = await screen.findByRole("region", { name: "Live session" });
      await act(async () => {
        fireEvent.click(within(banner).getByRole("button", { name: "Stop" }));
      });
      await waitFor(() => expect(screen.queryByRole("region", { name: "Live session" })).toBeNull());
      expect(mock.calls.some((c) => c.name === "liveStop")).toBe(true);
      expect(screen.getByRole("status")).toHaveTextContent("Live session ended.");
    } finally {
      restoreAudio();
    }
  });

  it("has no violations with the banner showing", async () => {
    restore?.();
    restore = setIpc(createMockIpc({ preferences: LIVE_ON, live: { keys: ["gemini"], script: [] } }));
    const restoreAudio = setLiveAudio(fakeLiveAudio().audio);
    try {
      const { container } = render(<App />);
      await screen.findByRole("button", { name: "Live" });
      await act(async () => {
        await startLive("conversation");
      });
      await screen.findByRole("region", { name: "Live session" });
      await expectNoA11yViolations(container);
    } finally {
      restoreAudio();
    }
  });
});

describe("App accessibility", () => {
  it("has no violations in the shell and nav", async () => {
    const { container } = render(<App />);
    await screen.findByRole("heading", { level: 1, name: "Practice" });
    // axe reports these page-level rules as "needs review" inside jsdom, so
    // assert the landmarks directly.
    expect(screen.getAllByRole("main")).toHaveLength(1);
    expect(screen.getAllByRole("navigation")).toHaveLength(1);
    await expectNoA11yViolations(container);
  });

  it("has no violations with the shortcut sheet open", async () => {
    const { container } = render(<App />);
    await screen.findByRole("heading", { level: 1, name: "Practice" });
    fireEvent.keyDown(document, { key: "?" });
    await screen.findByRole("dialog", { name: "Keyboard shortcuts" });
    await expectNoA11yViolations(container);
  });

  it("has no violations on onboarding", async () => {
    restore?.();
    restore = setIpc(createMockIpc({ preferences: { onboarded: false } }));
    const { container } = render(<App />);
    await screen.findByRole("heading", { name: "Welcome" });
    await expectNoA11yViolations(container);
  });

  it.each(["review", "decks", "progress", "settings"])(
    "has no violations on the %s route inside the shell",
    async (route) => {
      window.location.hash = `#/${route}`;
      const { container } = render(<App />);
      await screen.findByRole("navigation", { name: "Main" });
      await screen.findByRole("heading", { level: 1 });
      await expectNoA11yViolations(container);
    },
  );
});
