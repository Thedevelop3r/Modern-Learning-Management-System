import { describe, expect, it } from "vitest";
import { formatAssignmentScore } from "./format";
import type { MyAssignment } from "./api/types";

const base: MyAssignment = {
  id: "1",
  section_id: "s1",
  title: "Essay",
  instructions: null,
  due_at: null,
  max_points: 100,
  allow_late: false,
  published: true,
  category_id: null,
  section_code: "A",
  course_code: "CS101",
  course_title: "Intro to CS",
  score: null,
  submitted: false,
};

describe("formatAssignmentScore", () => {
  it("shows 'Not submitted' when there's no submission", () => {
    expect(formatAssignmentScore(base)).toBe("Not submitted");
  });

  it("shows 'Not graded yet' once submitted but ungraded", () => {
    expect(formatAssignmentScore({ ...base, submitted: true })).toBe("Not graded yet");
  });

  it("shows the score out of max points once graded", () => {
    expect(formatAssignmentScore({ ...base, submitted: true, score: 87 })).toBe("87 / 100");
  });
});
