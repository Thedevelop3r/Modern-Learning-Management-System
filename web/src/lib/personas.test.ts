import { describe, expect, it } from "vitest";
import { personaForRoles, personaFromPath } from "./personas";

describe("personaForRoles", () => {
  it("maps owner/admin roles to the organization console", () => {
    expect(personaForRoles(["owner"])).toBe("organization");
    expect(personaForRoles(["admin"])).toBe("organization");
  });

  it("maps teacher roles to the staff console", () => {
    expect(personaForRoles(["teacher"])).toBe("staff");
  });

  it("maps the student role to the student portal", () => {
    expect(personaForRoles(["student"])).toBe("students");
  });

  it("falls back to the student portal for unrecognised or no roles", () => {
    expect(personaForRoles([])).toBe("students");
    expect(personaForRoles(["registrar@MAIN"])).toBe("students");
  });

  it("maps a guardian's linked-students tiebreak to the guardian portal", () => {
    expect(personaForRoles([], true)).toBe("guardian");
    expect(personaForRoles(["registrar@MAIN"], true)).toBe("guardian");
    // A staff role always wins over the tiebreak — a real staff account
    // never has linked students in the first place, but the precedence
    // should hold regardless.
    expect(personaForRoles(["teacher"], true)).toBe("staff");
  });
});

describe("personaFromPath", () => {
  it("finds the persona owning a given route", () => {
    expect(personaFromPath("/organization/staff")).toMatchObject({ key: "organization" });
    expect(personaFromPath("/staff/gradebook")).toMatchObject({ key: "staff" });
  });

  it("returns undefined for an unknown route", () => {
    expect(personaFromPath("/nope")).toBeUndefined();
  });
});
