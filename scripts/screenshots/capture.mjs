// Captures screenshots of every persona's main screens into screenshots/.
//
// Needs the Compose stack running and seeded (scripts/seed_demo.py). Run it
// in the Playwright image so no browser has to be installed locally:
//
//   docker run --rm --network host -v "$PWD:/repo" -w /repo/scripts/screenshots \
//     mcr.microsoft.com/playwright:v1.49.1-noble \
//     sh -c "npm i --no-save --no-audit --no-fund playwright@1.49.1 && node capture.mjs"
//
// Pages are reached by clicking the app's own links, not by loading URLs,
// because the access token lives in memory and a full page load drops it
// (see nextup/02-session-restore-on-reload.md).

import { chromium } from "playwright";
import { mkdirSync } from "node:fs";

const WEB = process.env.WEB ?? "http://localhost:3000";
const SLUG = process.env.SLUG ?? "greenfield";
// The local demo password from scripts/seed_demo.py.
const PASSWORD = process.env.DEMO_PASSWORD ?? "Demo-pass-2026!";
const PLATFORM_USER = process.env.PLATFORM_USER ?? "mlmsadmin";
const PLATFORM_PASSWORD = process.env.PLATFORM_PASSWORD ?? "mlmspassword";
const OUT = process.env.OUT ?? "../../screenshots";

mkdirSync(OUT, { recursive: true });
let count = 0;
const failures = [];

async function settle(page) {
  await page.waitForLoadState("networkidle").catch(() => {});
  await page.waitForTimeout(900);
}

async function shot(page, name) {
  await settle(page);
  // Dismiss the "Welcome back" toast so it doesn't cover the page.
  await page.getByRole("button", { name: "Close" }).first().click({ timeout: 500 }).catch(() => {});
  await page.waitForTimeout(300);
  count += 1;
  const file = `${OUT}/${String(count).padStart(2, "0")}-${name}.png`;
  await page.screenshot({ path: file, fullPage: false });
  console.log("saved", file);
}

async function go(page, href, name) {
  try {
    await page.locator(`a[href="${href}"]`).first().click({ timeout: 8000 });
    await page.waitForURL((url) => url.pathname === href, { timeout: 15000 });
    await shot(page, name);
  } catch (err) {
    failures.push(`${name}: ${err.message.split("\n")[0]}`);
  }
}

async function tenantLogin(browser, username) {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  const page = await context.newPage();
  await page.goto(`${WEB}/?tenant=${SLUG}`);
  await page.getByLabel("Organisation address").fill(SLUG);
  await page.getByLabel("Email or username").fill(username);
  await page.getByLabel("Password").fill(PASSWORD);
  await page.getByRole("button", { name: "Continue" }).click();
  await page.waitForURL((url) => url.pathname !== "/", { timeout: 20000 });
  return { context, page };
}

const browser = await chromium.launch({
  args: ["--use-fake-ui-for-media-stream", "--use-fake-device-for-media-stream"],
});

// Public pages
{
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  const page = await context.newPage();
  await page.goto(`${WEB}/?tenant=${SLUG}`);
  await shot(page, "sign-in");
  await page.goto(`${WEB}/signup`);
  await shot(page, "organisation-signup");
  await page.goto(`${WEB}/platform-login`);
  await shot(page, "platform-sign-in");
  await page.goto(`${WEB}/apply?tenant=${SLUG}`);
  await shot(page, "admission-portal-public");
  await context.close();
}

// Organisation admin
{
  const { context, page } = await tenantLogin(browser, `sara@${SLUG}.edu.pk`);
  await shot(page, "org-overview");
  // Timetable needs an offering and section picked first.
  try {
    await page.locator('a[href="/organization/timetable"]').first().click();
    await page.waitForURL((url) => url.pathname === "/organization/timetable");
    await settle(page);
    await page.getByLabel("Offering").click();
    await page.getByRole("option").first().click();
    await settle(page);
    await page.getByLabel("Section").click();
    await page.getByRole("option").first().click();
    await shot(page, "org-timetable");
  } catch (err) {
    failures.push(`org-timetable: ${err.message.split("\n")[0]}`);
  }
  for (const [href, name] of [
    ["/organization/students", "org-students"],
    ["/organization/staff", "org-staff"],
    ["/organization/admissions", "org-admissions"],
    ["/organization/admission-portal", "org-admission-portal-settings"],
    ["/organization/programs", "org-programs"],
    ["/organization/courses", "org-courses"],
    ["/organization/grading", "org-grading"],
    ["/organization/library", "org-library"],
    ["/organization/certificates", "org-certificates"],
    ["/organization/analytics", "org-analytics"],
    ["/organization/finance", "org-finance"],
    ["/organization/leave-requests", "org-leave-requests"],
    ["/organization/mail", "org-mail"],
    ["/organization/settings", "org-settings"],
  ]) {
    await go(page, href, name);
  }
  await context.close();
}

// Organisation admin, light mode (the app starts in dark mode)
{
  const { context, page } = await tenantLogin(browser, `sara@${SLUG}.edu.pk`);
  await settle(page);
  await page.getByRole("button", { name: "Switch to light mode" }).click();
  await go(page, "/organization/students", "org-students-light");
  await go(page, "/organization/courses", "org-courses-light");
  await context.close();
}

// Teacher
{
  const { context, page } = await tenantLogin(browser, "ali.raza");
  await shot(page, "teacher-overview");
  await go(page, "/staff/classes", "teacher-classes");
  await go(page, "/staff/gradebook", "teacher-gradebook");
  await go(page, "/staff/messages", "teacher-messages");
  await context.close();
}

// Student
{
  const { context, page } = await tenantLogin(browser, "zara.khan");
  await shot(page, "student-overview");
  for (const [href, name] of [
    ["/students/enrollments", "student-courses"],
    ["/students/calendar", "student-calendar"],
    ["/students/quizzes", "student-quizzes"],
    ["/students/exams", "student-exams"],
    ["/students/invoices", "student-invoices"],
    ["/students/live-sessions", "student-live-classes"],
    ["/students/messages", "student-messages"],
  ]) {
    await go(page, href, name);
  }
  await context.close();
}

// Guardian
{
  const { context, page } = await tenantLogin(browser, "ayesha.khan");
  await shot(page, "guardian-overview");
  await context.close();
}

// Platform staff
{
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  const page = await context.newPage();
  await page.goto(`${WEB}/platform-login`);
  await page.getByLabel("Email").fill(PLATFORM_USER);
  await page.getByLabel("Password").fill(PLATFORM_PASSWORD);
  await page.getByRole("button", { name: /sign in/i }).click();
  await page.waitForURL((url) => url.pathname.startsWith("/provisioner"), { timeout: 20000 }).catch(() => {});
  await shot(page, "platform-overview");
  await go(page, "/provisioner/organizations", "platform-organizations");
  await go(page, "/provisioner/migrations", "platform-migrations");
  await context.close();
}

// Phone width
{
  const context = await browser.newContext({ viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true });
  const page = await context.newPage();
  await page.goto(`${WEB}/?tenant=${SLUG}`);
  await page.getByLabel("Organisation address").fill(SLUG);
  await page.getByLabel("Email or username").fill("zara.khan");
  await page.getByLabel("Password").fill(PASSWORD);
  await page.getByRole("button", { name: "Continue" }).click();
  await page.waitForURL((url) => url.pathname !== "/", { timeout: 20000 }).catch(() => {});
  await shot(page, "student-overview-phone");
  await context.close();
}

await browser.close();
console.log(`\n${count} screenshots`);
if (failures.length) {
  console.log("failed:");
  for (const f of failures) console.log("  " + f);
}
