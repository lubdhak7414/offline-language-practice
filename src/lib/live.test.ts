import { describe, expect, it } from "vitest";

import {
  LIVE_CONSENT_PARAGRAPHS,
  estimateLiveCost,
  formatClock,
  formatEstimate,
  friendlyLiveError,
  isValidLiveModel,
  liveCodeMessage,
  liveEndMessage,
} from "./live";

describe("isValidLiveModel", () => {
  it("matches prefs.rs: letters, digits, dot, dash, underscore, 1 to 64", () => {
    for (const ok of ["a", "gemini-3.8-live", "gpt_realtime.2", "x".repeat(64)]) {
      expect(isValidLiveModel(ok)).toBe(true);
    }
    for (const bad of ["", " ", "a b", "a/b", "é", "x".repeat(65), "a\n"]) {
      expect(isValidLiveModel(bad)).toBe(false);
    }
  });
});

describe("friendlyLiveError", () => {
  it("turns each backend prefix into something to act on", () => {
    expect(friendlyLiveError("LIVE_NO_KEY: none")).toMatch(/Add your API key/);
    expect(friendlyLiveError("LIVE_DISABLED: off")).toMatch(/turned off/);
    expect(friendlyLiveError("LIVE_CONSENT_REQUIRED: x")).toMatch(/accept the notice/);
    expect(friendlyLiveError("LIVE_BUSY: x")).toMatch(/already running/);
    expect(friendlyLiveError("boom")).toBe("Live conversation is unavailable: boom");
  });

  it("has a message for every error code and end reason", () => {
    for (const code of ["no_network", "auth", "forbidden", "quota", "timeout", "provider", "unknown"] as const) {
      expect(liveCodeMessage(code).length).toBeGreaterThan(5);
    }
    for (const r of ["user", "cap", "idle", "provider", "error", "disabled"] as const) {
      expect(liveEndMessage(r).length).toBeGreaterThan(5);
    }
  });
});

describe("estimateLiveCost", () => {
  it("is null until the provider reports anything, never a made-up zero", () => {
    expect(estimateLiveCost("gemini", { input: null, output: null })).toBeNull();
  });

  it("prices tokens per million, per provider", () => {
    expect(estimateLiveCost("gemini", { input: 1_000_000, output: 1_000_000 })).toBe(15);
    expect(estimateLiveCost("openai", { input: 1_000_000, output: 0 })).toBe(32);
    expect(estimateLiveCost("gemini", { input: null, output: 500_000 })).toBe(6);
  });

  it("formats small figures without pretending to precision", () => {
    expect(formatEstimate(0.001)).toBe("under $0.01");
    expect(formatEstimate(0.0132)).toBe("about $0.01");
    expect(formatEstimate(3.6)).toBe("about $3.60");
  });
});

describe("formatClock", () => {
  it("reads minutes and zero-padded seconds, never negative", () => {
    expect(formatClock(0)).toBe("0:00");
    expect(formatClock(65_900)).toBe("1:05");
    expect(formatClock(600_000)).toBe("10:00");
    expect(formatClock(-5)).toBe("0:00");
  });
});

describe("consent copy", () => {
  const text = LIVE_CONSENT_PARAGRAPHS.join(" ");

  it("says what is shared, who bills, that it is not scoring and that the free tier may be used", () => {
    expect(text).toMatch(/sends what you say, from your microphone/);
    expect(text).toMatch(/provider bills you directly/);
    expect(text).toMatch(/does not score your pronunciation/);
    expect(text).toMatch(/Google may use the content to improve its products/);
  });

  it("avoids the words the brand rules forbid", () => {
    expect(text).not.toMatch(/\b(AI|chatbot|bot|automation|algorithm|machine learning)\b/i);
  });
});
