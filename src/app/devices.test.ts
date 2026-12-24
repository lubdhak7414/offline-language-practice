import { afterEach, describe, expect, it, vi } from "vitest";
import { listMics } from "./devices";

function stubDevices(devices: Partial<MediaDeviceInfo>[] | undefined) {
  Object.defineProperty(navigator, "mediaDevices", {
    configurable: true,
    value: devices ? { enumerateDevices: vi.fn().mockResolvedValue(devices) } : undefined,
  });
}

describe("listMics", () => {
  afterEach(() => {
    Reflect.deleteProperty(navigator, "mediaDevices");
  });

  it("returns only audio inputs", async () => {
    stubDevices([
      { kind: "audioinput", deviceId: "a", label: "Desk mic" },
      { kind: "videoinput", deviceId: "v", label: "Camera" },
      { kind: "audiooutput", deviceId: "o", label: "Speakers" },
    ]);
    expect(await listMics()).toEqual([{ id: "a", label: "Desk mic" }]);
  });

  it("gives an unlabelled microphone a numbered stand-in name", async () => {
    stubDevices([
      { kind: "audioinput", deviceId: "a", label: "" },
      { kind: "audioinput", deviceId: "b", label: "" },
    ]);
    expect((await listMics()).map((m) => m.label)).toEqual(["Microphone 1", "Microphone 2"]);
  });

  it("drops entries with an empty id", async () => {
    stubDevices([{ kind: "audioinput", deviceId: "", label: "Hidden" }]);
    expect(await listMics()).toEqual([]);
  });

  it("is empty when the device list is not available", async () => {
    stubDevices(undefined);
    expect(await listMics()).toEqual([]);
  });
});
