import { afterEach, describe, expect, it } from "vitest";
import { applyTheme } from "./theme";

describe("applyTheme", () => {
  afterEach(() => document.documentElement.removeAttribute("data-theme"));

  it("sets light and dark on the root element", () => {
    applyTheme("dark");
    expect(document.documentElement.getAttribute("data-theme")).toBe("dark");
    applyTheme("light");
    expect(document.documentElement.getAttribute("data-theme")).toBe("light");
  });

  it("removes the override for system and for anything unknown", () => {
    applyTheme("dark");
    applyTheme("system");
    expect(document.documentElement.hasAttribute("data-theme")).toBe(false);
    applyTheme("dark");
    applyTheme("sepia");
    expect(document.documentElement.hasAttribute("data-theme")).toBe(false);
  });
});
