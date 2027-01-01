import { expect, type Page } from "@playwright/test";

export const DEMO_PASSWORD = process.env.E2E_DEMO_PASSWORD ?? "GreenfieldDemo!2026";
export const DEMO_TENANT = process.env.E2E_TENANT ?? "greenfield";

export const DEMO_ACCOUNTS = {
  owner: process.env.E2E_OWNER_LOGIN ?? `sara@${DEMO_TENANT}.edu.pk`,
  teacher: process.env.E2E_TEACHER_LOGIN ?? "bilal.ahmed",
  student: process.env.E2E_STUDENT_LOGIN ?? "zoya.khan",
  guardian: process.env.E2E_GUARDIAN_LOGIN ?? `ayesha@${DEMO_TENANT}.example.com`,
  platformAdmin: process.env.E2E_PLATFORM_ADMIN ?? "admin@modernlms.local",
  platformPassword: process.env.E2E_PLATFORM_PASSWORD ?? "ChangeMeImmediately!1",
};

/**
 * Signs into a tenant portal via the landing page sign-in form and waits
 * for navigation away from `/`.
 */
export async function signInTenant(page: Page, login: string, password = DEMO_PASSWORD): Promise<void> {
  await page.goto(`/?tenant=${encodeURIComponent(DEMO_TENANT)}`);
  await page.getByLabel(/email or username/i).fill(login);
  await page.getByLabel(/password/i).fill(password);
  await page.getByRole("button", { name: /sign in/i }).click();
  await expect(page).not.toHaveURL(/\/(\?.*)?$/);
}

/**
 * Signs into the platform provisioner console at `/platform-login`.
 */
export async function signInPlatform(
  page: Page,
  email = DEMO_ACCOUNTS.platformAdmin,
  password = DEMO_ACCOUNTS.platformPassword,
): Promise<void> {
  await page.goto("/platform-login");
  await page.getByLabel(/email/i).fill(email);
  await page.getByLabel(/password/i).fill(password);
  await page.getByRole("button", { name: /sign in/i }).click();
  await expect(page).toHaveURL(/\/provisioner/);
}
