import { describe, expect, it } from "vitest";

import { applyLiveText, closeLiveTurns, type LiveTurn } from "./liveTranscript";

const texts = (turns: LiveTurn[]) => turns.map((t) => `${t.role}:${t.text}${t.open ? "…" : ""}`);

describe("applyLiveText", () => {
  it("builds one turn from fragments and closes it on done", () => {
    let t = applyLiveText([], "user", "Hello, how", false);
    t = applyLiveText(t, "user", " are you?", false);
    expect(texts(t)).toEqual(["user:Hello, how are you?…"]);
    t = applyLiveText(t, "user", "", true);
    expect(texts(t)).toEqual(["user:Hello, how are you?"]);
  });

  it("a closing event that repeats the whole turn replaces it instead of doubling it", () => {
    let t = applyLiveText([], "model", "Nice to ", false);
    t = applyLiveText(t, "model", "meet you.", false);
    t = applyLiveText(t, "model", "Nice to meet you.", true);
    expect(texts(t)).toEqual(["model:Nice to meet you."]);
  });

  it("a closing event with only a final fragment is appended", () => {
    let t = applyLiveText([], "model", "See you", false);
    t = applyLiveText(t, "model", " soon.", true);
    expect(texts(t)).toEqual(["model:See you soon."]);
  });

  it("a new speaker closes the other speaker's open turn", () => {
    let t = applyLiveText([], "user", "Hi", false);
    t = applyLiveText(t, "model", "Hello", false);
    expect(texts(t)).toEqual(["user:Hi", "model:Hello…"]);
    t = applyLiveText(t, "user", "Wait", false);
    expect(texts(t)).toEqual(["user:Hi", "model:Hello", "user:Wait…"]);
  });

  it("ignores an empty fragment when nothing is open and keeps ids increasing", () => {
    expect(applyLiveText([], "user", "", true)).toEqual([]);
    let t = applyLiveText([], "user", "a", true);
    t = applyLiveText(t, "model", "b", true);
    expect(t.map((x) => x.id)).toEqual([1, 2]);
  });

  it("does not mutate its input", () => {
    const before = applyLiveText([], "user", "a", false);
    const snapshot = JSON.stringify(before);
    applyLiveText(before, "user", "b", true);
    applyLiveText(before, "model", "c", false);
    expect(JSON.stringify(before)).toBe(snapshot);
  });
});

describe("closeLiveTurns", () => {
  it("closes whatever is open", () => {
    const t = applyLiveText([], "model", "Hel", false);
    expect(texts(closeLiveTurns(t))).toEqual(["model:Hel"]);
  });
});
