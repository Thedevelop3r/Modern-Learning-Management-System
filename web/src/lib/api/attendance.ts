import { apiRequest } from "./http";

export interface StudentAttendanceRecord {
  id: string;
  section_id: string;
  session_date: string;
  student_user_id: string;
  student_id: string;
  display_name: string;
  status: "present" | "absent" | "late" | "excused";
  note: string | null;
  section_code: string;
  course_code: string;
  course_title: string;
}

export function myAttendance(
  origin: string,
  accessToken: string,
): Promise<StudentAttendanceRecord[]> {
  return apiRequest<StudentAttendanceRecord[]>(origin, "/v1/me/attendance", { accessToken });
}
