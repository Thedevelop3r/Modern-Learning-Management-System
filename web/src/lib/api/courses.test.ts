import { afterEach, describe, expect, it, vi } from "vitest";
import { createCourse, deleteCourse, listCourses } from "./courses";

describe("courses api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("lists courses against /v1/courses", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listCourses("http://api.test", "token-123");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/courses");
    expect(init.method).toBe("GET");
  });

  it("creates a course with a POST to /v1/courses", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await createCourse("http://api.test", "token-123", { code: "CS101", title: "Intro to CS" });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/courses");
    expect(init.method).toBe("POST");
  });

  it("deletes a course with a DELETE to /v1/courses/{id}", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetchMock);

    await deleteCourse("http://api.test", "token-123", "course-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/courses/course-1");
    expect(init.method).toBe("DELETE");
  });
});
