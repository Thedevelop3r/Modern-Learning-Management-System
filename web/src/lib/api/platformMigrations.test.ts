import { afterEach, describe, expect, it, vi } from "vitest";
import { getMigrationsStatus } from "./platformMigrations";

describe("platformMigrations api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("reads the migrations dashboard", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await getMigrationsStatus("http://platform.test", "token-123");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://platform.test/v1/platform/migrations");
  });
});
