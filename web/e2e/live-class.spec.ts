import { expect, test } from "@playwright/test";
import { DEMO_ACCOUNTS, signInTenant } from "./fixtures";

test.describe("Live class smoke test", () => {
  test.skip(
    ({ browserName }) => browserName !== "chromium",
    "Fake media stream flags are configured for Chromium",
  );

  test("teacher and student can open live sessions page", async ({ browser }) => {
    const teacherCtx = await browser.newContext({ permissions: ["camera", "microphone"] });
    const studentCtx = await browser.newContext({ permissions: ["camera", "microphone"] });
    const teacherPage = await teacherCtx.newPage();
    const studentPage = await studentCtx.newPage();

    try {
      await signInTenant(teacherPage, DEMO_ACCOUNTS.teacher);
      await signInTenant(studentPage, DEMO_ACCOUNTS.student);

      await teacherPage.goto("/staff/classes");
      await studentPage.goto("/students/live-sessions");

      await expect(teacherPage.getByRole("main")).toBeVisible();
      await expect(studentPage.getByRole("main")).toBeVisible();
    } finally {
      await teacherCtx.close();
      await studentCtx.close();
    }
  });
});
