import { describe, expect, it } from "vitest";
import { requestPractice, takePracticeRequest } from "./handoff";

describe("practice hand-off", () => {
  it("returns the requested prompt once and then forgets it", () => {
    requestPractice("builtin-conversation-3");
    expect(takePracticeRequest()).toBe("builtin-conversation-3");
    expect(takePracticeRequest()).toBeNull();
  });

  it("is empty when nothing was requested", () => {
    expect(takePracticeRequest()).toBeNull();
  });

  it("keeps only the latest request", () => {
    requestPractice("a");
    requestPractice("b");
    expect(takePracticeRequest()).toBe("b");
  });
});
