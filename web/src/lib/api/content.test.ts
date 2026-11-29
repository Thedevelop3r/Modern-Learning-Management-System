import { afterEach, describe, expect, it, vi } from "vitest";
import {
  completeLesson,
  createLesson,
  createModule,
  deleteLesson,
  deleteModule,
  listContent,
} from "./content";

describe("content api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("lists a section's modules and lessons", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listContent("http://api.test", "token-123", "section-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/sections/section-1/content");
    expect(init.method).toBe("GET");
  });

  it("creates a module with a POST to /v1/sections/{id}/modules", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await createModule("http://api.test", "token-123", "section-1", { title: "Week 1" });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/sections/section-1/modules");
    expect(init.method).toBe("POST");
  });

  it("deletes a module with a DELETE to /v1/modules/{id}", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetchMock);

    await deleteModule("http://api.test", "token-123", "module-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/modules/module-1");
    expect(init.method).toBe("DELETE");
  });

  it("creates a lesson with a POST to /v1/modules/{id}/lessons", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await createLesson("http://api.test", "token-123", "module-1", {
      title: "Intro",
      kind: "text",
      body: "Hello",
    });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/modules/module-1/lessons");
    expect(init.method).toBe("POST");
  });

  it("deletes a lesson with a DELETE to /v1/lessons/{id}", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetchMock);

    await deleteLesson("http://api.test", "token-123", "lesson-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/lessons/lesson-1");
    expect(init.method).toBe("DELETE");
  });

  it("marks a lesson complete with a POST to /v1/lessons/{id}/complete", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetchMock);

    await completeLesson("http://api.test", "token-123", "lesson-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/lessons/lesson-1/complete");
    expect(init.method).toBe("POST");
  });
});
