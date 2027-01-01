import { afterEach, describe, expect, it, vi } from "vitest";
import { registerDevice, unregisterDevice } from "./devices";

describe("devices API", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("registers a web push device token via POST /v1/me/devices", async () => {
    const fetchMock = vi.spyOn(globalThis, "fetch").mockResolvedValue(
      new Response(JSON.stringify({ platform: "web", token: "tok-123" }), {
        status: 200,
        headers: { "Content-Type": "application/json" },
      }),
    );

    const result = await registerDevice("http://localhost:8080", "jwt-token", "web", "tok-123");
    expect(result).toEqual({ platform: "web", token: "tok-123" });
    expect(fetchMock).toHaveBeenCalledTimes(1);
    const [url, init] = fetchMock.mock.calls[0];
    expect(url.toString()).toBe("http://localhost:8080/v1/me/devices");
    expect(init?.method).toBe("POST");
    expect(JSON.parse(String(init?.body))).toEqual({ platform: "web", token: "tok-123" });
  });

  it("unregisters a device token via DELETE /v1/me/devices/{token}", async () => {
    const fetchMock = vi
      .spyOn(globalThis, "fetch")
      .mockResolvedValue(new Response(null, { status: 204 }));

    await unregisterDevice("http://localhost:8080", "jwt-token", "tok/with+chars");
    expect(fetchMock).toHaveBeenCalledTimes(1);
    const [url, init] = fetchMock.mock.calls[0];
    expect(url.toString()).toBe("http://localhost:8080/v1/me/devices/tok%2Fwith%2Bchars");
    expect(init?.method).toBe("DELETE");
  });
});
