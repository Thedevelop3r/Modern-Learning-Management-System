/**
 * Placeholder data for the portal overview dashboards (see PROGRESS.md).
 * Replaced screen-by-screen as each is wired to the real backend — never
 * silently left in once a screen ships for real, per PROGRESS.md §0.
 */

const trendUp = [8, 10, 9, 12, 14, 13, 16, 18, 17, 20, 22, 24];
const trendDown = [24, 22, 23, 20, 18, 19, 16, 15, 13, 12, 11, 9];
const trendFlat = [12, 13, 12, 14, 13, 14, 15, 14, 15, 16, 15, 16];

export type StatDatum = {
  label: string;
  value: string;
  delta?: string;
  trend: number[];
  direction: "up" | "down";
  /** Which direction counts as "good" for delta coloring — defaults to "up". */
  goodDirection?: "up" | "down";
};

export const provisionerMock = {
  stats: [
    { label: "Active organizations", value: "312", delta: "+18", trend: trendUp, direction: "up" as const },
    { label: "Pending verification", value: "7", delta: "-3", trend: trendDown, direction: "down" as const },
    { label: "Suspended tenants", value: "4", delta: "+1", trend: trendFlat, direction: "up" as const, goodDirection: "down" as const },
    { label: "Students on the platform", value: "48.2K", delta: "+6.4%", trend: trendUp, direction: "up" as const },
  ] satisfies StatDatum[],
  organizations: [
    { name: "High Physics School", slug: "hps", status: "active", students: 842 },
    { name: "Riverside Academy", slug: "riverside", status: "active", students: 120 },
    { name: "Nova International", slug: "nova", status: "provisioning", students: 0 },
    { name: "City College", slug: "city-college", status: "active", students: 2140 },
    { name: "Orbit Learning", slug: "orbit", status: "suspended", students: 56 },
  ],
};

export const organizationMock = {
  stats: [
    { label: "Active students", value: "842", delta: "+24", trend: trendUp, direction: "up" as const },
    { label: "Staff accounts", value: "61", delta: "+2", trend: trendFlat, direction: "up" as const },
    { label: "Pending admissions", value: "15", delta: "+5", trend: trendUp, direction: "up" as const },
    { label: "Fee collection", value: "94%", delta: "+1.2%", trend: trendUp, direction: "up" as const },
  ] satisfies StatDatum[],
  students: [
    { name: "Zoya Khan", program: "Grade 5", status: "active", guardian: "Imran Khan" },
    { name: "Ali Raza", program: "Grade 8", status: "active", guardian: "Ayesha Malik" },
    { name: "Omar Sheikh", program: "Grade 3", status: "active", guardian: "Nida Sheikh" },
    { name: "Hamza Ali", program: "BSCS", status: "graduated", guardian: "—" },
  ],
};

export const studentMock = {
  stats: [
    { label: "Current GPA", value: "3.72", delta: "+0.08", trend: trendUp, direction: "up" as const },
    { label: "Attendance", value: "96%", delta: "-1%", trend: trendDown, direction: "down" as const, goodDirection: "up" as const },
    { label: "Assignments due", value: "3", trend: trendFlat, direction: "up" as const },
    { label: "Unread announcements", value: "2", trend: trendFlat, direction: "up" as const },
  ] satisfies StatDatum[],
  enrollments: [
    { course: "Physics 101", teacher: "Mr. Siddiqui", grade: "A-", progress: 82 },
    { course: "Calculus II", teacher: "Ms. Fatima", grade: "B+", progress: 74 },
    { course: "World History", teacher: "Mr. Baig", grade: "A", progress: 91 },
  ],
};

export const staffMock = {
  stats: [
    { label: "Active classes", value: "6", trend: trendFlat, direction: "up" as const },
    { label: "Students taught", value: "184", delta: "+12", trend: trendUp, direction: "up" as const },
    { label: "Pending grading", value: "27", delta: "+9", trend: trendUp, direction: "up" as const, goodDirection: "down" as const },
    { label: "Avg. class score", value: "81%", delta: "+2%", trend: trendUp, direction: "up" as const },
  ] satisfies StatDatum[],
  classes: [
    { name: "Physics 101 — Section A", students: 32, nextSession: "Mon 9:00 AM" },
    { name: "Physics 101 — Section B", students: 29, nextSession: "Mon 11:00 AM" },
    { name: "Advanced Mechanics", students: 18, nextSession: "Tue 2:00 PM" },
  ],
};
