import { describe, expect, it } from "vitest";
import { isRtlLocale, isUiLocale, translate } from "./index";

describe("web i18n", () => {
  it("translates keys for English, Arabic, and Urdu with interpolation", () => {
    expect(translate("en", "shell.workspace", { persona: "Student" })).toBe("Student workspace");
    expect(translate("ar", "shell.workspace", { persona: "طالب" })).toBe("مساحة عمل طالب");
    expect(translate("ur", "students.calendar.title")).toBe("کیلنڈر");
  });

  it("identifies RTL locales accurately", () => {
    expect(isRtlLocale("en")).toBe(false);
    expect(isRtlLocale("ar")).toBe(true);
    expect(isRtlLocale("ur")).toBe(true);
    expect(isUiLocale("ar")).toBe(true);
    expect(isUiLocale("xx")).toBe(false);
  });
});
