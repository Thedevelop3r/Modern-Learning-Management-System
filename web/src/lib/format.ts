import type { MyAssignment } from "@/lib/api/types";

export function formatAssignmentScore(a: MyAssignment): string {
  if (!a.submitted) return "Not submitted";
  if (a.score === null) return "Not graded yet";
  return `${a.score} / ${a.max_points}`;
}
