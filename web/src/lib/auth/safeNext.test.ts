import { describe, expect, it } from "vitest";
import { safeNextPath } from "./safeNext";

describe("safeNextPath", () => {
  it("accepts normal relative paths", () => {
    expect(safeNextPath("/organization/students", "/organization")).toBe("/organization/students");
    expect(safeNextPath("/staff/gradebook?term=1", "/staff")).toBe("/staff/gradebook?term=1");
  });

  it("rejects empty, external, protocol-relative, and backslash paths", () => {
    expect(safeNextPath(null, "/students")).toBe("/students");
    expect(safeNextPath(undefined, "/students")).toBe("/students");
    expect(safeNextPath("", "/students")).toBe("/students");
    expect(safeNextPath("https://evil.example/phish", "/students")).toBe("/students");
    expect(safeNextPath("//evil.example/phish", "/students")).toBe("/students");
    expect(safeNextPath("/\\evil.example", "/students")).toBe("/students");
    expect(safeNextPath("organization/students", "/students")).toBe("/students");
  });
});
