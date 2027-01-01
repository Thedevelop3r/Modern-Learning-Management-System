import { expect, test } from "@playwright/test";
import { DEMO_ACCOUNTS, signInPlatform, signInTenant } from "./fixtures";

test.describe("Portal sign-in and core flows", () => {
  test("admin signs in, views students, and session survives reload", async ({ page }) => {
    await signInTenant(page, DEMO_ACCOUNTS.owner);
    await page.goto("/organization/students");
    await expect(page.getByRole("heading", { name: /students/i })).toBeVisible();

    await page.reload();
    await expect(page).toHaveURL(/\/organization\/students/);
    await expect(page.getByRole("heading", { name: /students/i })).toBeVisible();
  });

  test("teacher opens classes, calendar, and gradebook", async ({ page }) => {
    await signInTenant(page, DEMO_ACCOUNTS.teacher);

    await page.goto("/staff/classes");
    await expect(page.getByRole("main")).toBeVisible();

    await page.goto("/staff/calendar");
    await expect(page.getByRole("heading", { name: /calendar/i })).toBeVisible();

    await page.goto("/staff/gradebook");
    await expect(page.getByRole("main")).toBeVisible();
  });

  test("student opens enrollments and calendar", async ({ page }) => {
    await signInTenant(page, DEMO_ACCOUNTS.student);

    await page.goto("/students/enrollments");
    await expect(page.getByRole("main")).toBeVisible();

    await page.goto("/students/calendar");
    await expect(page.getByRole("heading", { name: /calendar/i })).toBeVisible();
  });

  test("guardian opens overview, calendar, and notifications", async ({ page }) => {
    await signInTenant(page, DEMO_ACCOUNTS.guardian);

    await page.goto("/guardian");
    await expect(page.getByRole("main")).toBeVisible();

    await page.goto("/guardian/calendar");
    await expect(page.getByRole("heading", { name: /calendar/i })).toBeVisible();

    await page.goto("/guardian/notifications");
    await expect(page.getByRole("heading", { name: /notifications/i })).toBeVisible();
  });

  test("platform admin signs into provisioner console and views organizations", async ({ page }) => {
    await signInPlatform(page);
    await page.goto("/provisioner/organizations");
    await expect(page.getByRole("main")).toBeVisible();
  });
});
