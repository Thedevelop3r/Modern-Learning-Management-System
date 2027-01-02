import type { SvgIconProps } from "@mui/material/SvgIcon";
import DnsOutlinedIcon from "@mui/icons-material/DnsOutlined";
import CorporateFareOutlinedIcon from "@mui/icons-material/CorporateFareOutlined";
import SchoolOutlinedIcon from "@mui/icons-material/SchoolOutlined";
import BadgeOutlinedIcon from "@mui/icons-material/BadgeOutlined";
import WebOutlinedIcon from "@mui/icons-material/WebOutlined";
import MailOutlineIcon from "@mui/icons-material/MailOutline";
import DashboardOutlinedIcon from "@mui/icons-material/DashboardOutlined";
import GroupOutlinedIcon from "@mui/icons-material/GroupOutlined";
import ApartmentOutlinedIcon from "@mui/icons-material/ApartmentOutlined";
import SettingsOutlinedIcon from "@mui/icons-material/SettingsOutlined";
import MenuBookOutlinedIcon from "@mui/icons-material/MenuBookOutlined";
import AssignmentOutlinedIcon from "@mui/icons-material/AssignmentOutlined";
import ClassOutlinedIcon from "@mui/icons-material/ClassOutlined";
import GradingOutlinedIcon from "@mui/icons-material/GradingOutlined";
import CalendarMonthOutlinedIcon from "@mui/icons-material/CalendarMonthOutlined";
import EventNoteOutlinedIcon from "@mui/icons-material/EventNoteOutlined";
import CalculateOutlinedIcon from "@mui/icons-material/CalculateOutlined";
import TrendingUpOutlinedIcon from "@mui/icons-material/TrendingUpOutlined";
import ScheduleOutlinedIcon from "@mui/icons-material/ScheduleOutlined";
import TuneOutlinedIcon from "@mui/icons-material/TuneOutlined";
import LocalLibraryOutlinedIcon from "@mui/icons-material/LocalLibraryOutlined";
import QuizOutlinedIcon from "@mui/icons-material/QuizOutlined";
import WorkspacePremiumOutlinedIcon from "@mui/icons-material/WorkspacePremiumOutlined";
import InsightsOutlinedIcon from "@mui/icons-material/InsightsOutlined";
import QrCode2OutlinedIcon from "@mui/icons-material/QrCode2Outlined";
import PaymentsOutlinedIcon from "@mui/icons-material/PaymentsOutlined";
import EventBusyOutlinedIcon from "@mui/icons-material/EventBusyOutlined";
import NotificationsOutlinedIcon from "@mui/icons-material/NotificationsOutlined";
import ReceiptLongOutlinedIcon from "@mui/icons-material/ReceiptLongOutlined";
import HowToRegOutlinedIcon from "@mui/icons-material/HowToRegOutlined";
import HistoryOutlinedIcon from "@mui/icons-material/HistoryOutlined";
import VideocamOutlinedIcon from "@mui/icons-material/VideocamOutlined";
import ChatBubbleOutlineOutlinedIcon from "@mui/icons-material/ChatBubbleOutlineOutlined";
import FamilyRestroomOutlinedIcon from "@mui/icons-material/FamilyRestroomOutlined";
import FlagOutlinedIcon from "@mui/icons-material/FlagOutlined";
import AccountCircleOutlinedIcon from "@mui/icons-material/AccountCircleOutlined";
import EventAvailableOutlinedIcon from "@mui/icons-material/EventAvailableOutlined";

export type PersonaKey = "provisioner" | "organization" | "students" | "staff" | "guardian";

type IconType = React.ComponentType<SvgIconProps>;

export type NavItem = {
  label: string;
  href: string;
  icon: IconType;
};

export type Persona = {
  key: PersonaKey;
  label: string;
  description: string;
  icon: IconType;
  accent: string;
  nav: NavItem[];
};

export const personas: Record<PersonaKey, Persona> = {
  provisioner: {
    key: "provisioner",
    label: "Provisioner",
    description: "Platform staff console",
    icon: DnsOutlinedIcon,
    accent: "#22D3EE",
    nav: [
      { label: "Overview", href: "/provisioner", icon: DashboardOutlinedIcon },
      { label: "Organizations", href: "/provisioner/organizations", icon: ApartmentOutlinedIcon },
      { label: "Migrations", href: "/provisioner/migrations", icon: HistoryOutlinedIcon },
      { label: "Settings", href: "/provisioner/settings", icon: SettingsOutlinedIcon },
    ],
  },
  organization: {
    key: "organization",
    label: "Organization",
    description: "School / org admin console",
    icon: CorporateFareOutlinedIcon,
    accent: "#6366F1",
    nav: [
      { label: "Overview", href: "/organization", icon: DashboardOutlinedIcon },
      { label: "Students", href: "/organization/students", icon: GroupOutlinedIcon },
      { label: "Staff", href: "/organization/staff", icon: BadgeOutlinedIcon },
      { label: "Admissions", href: "/organization/admissions", icon: HowToRegOutlinedIcon },
      { label: "Admission portal", href: "/organization/admission-portal", icon: WebOutlinedIcon },
      { label: "Programs", href: "/organization/programs", icon: MenuBookOutlinedIcon },
      { label: "Courses", href: "/organization/courses", icon: ClassOutlinedIcon },
      { label: "Timetable", href: "/organization/timetable", icon: ScheduleOutlinedIcon },
      { label: "Grading", href: "/organization/grading", icon: CalculateOutlinedIcon },
      { label: "Promotion", href: "/organization/promotion", icon: TrendingUpOutlinedIcon },
      { label: "Library", href: "/organization/library", icon: LocalLibraryOutlinedIcon },
      { label: "Certificates", href: "/organization/certificates", icon: WorkspacePremiumOutlinedIcon },
      { label: "Analytics", href: "/organization/analytics", icon: InsightsOutlinedIcon },
      { label: "Finance", href: "/organization/finance", icon: PaymentsOutlinedIcon },
      { label: "Leave requests", href: "/organization/leave-requests", icon: EventBusyOutlinedIcon },
      { label: "Mail", href: "/organization/mail", icon: MailOutlineIcon },
      { label: "Messages", href: "/organization/messages", icon: ChatBubbleOutlineOutlinedIcon },
      { label: "Moderation", href: "/organization/moderation", icon: FlagOutlinedIcon },
      { label: "Notifications", href: "/organization/notifications", icon: NotificationsOutlinedIcon },
      { label: "Custom fields", href: "/organization/custom-fields", icon: TuneOutlinedIcon },
      { label: "Audit log", href: "/organization/audit-log", icon: HistoryOutlinedIcon },
      { label: "Settings", href: "/organization/settings", icon: SettingsOutlinedIcon },
    ],
  },
  students: {
    key: "students",
    label: "Student",
    description: "Student portal",
    icon: SchoolOutlinedIcon,
    accent: "#8B5CF6",
    nav: [
      { label: "Overview", href: "/students", icon: DashboardOutlinedIcon },
      { label: "Enrollments", href: "/students/enrollments", icon: MenuBookOutlinedIcon },
      { label: "Grades", href: "/students/grades", icon: GradingOutlinedIcon },
      { label: "Calendar", href: "/students/calendar", icon: CalendarMonthOutlinedIcon },
      { label: "Live sessions", href: "/students/live-sessions", icon: VideocamOutlinedIcon },
      { label: "Exams", href: "/students/exams", icon: EventNoteOutlinedIcon },
      { label: "Quizzes", href: "/students/quizzes", icon: QuizOutlinedIcon },
      { label: "Library", href: "/students/library", icon: LocalLibraryOutlinedIcon },
      { label: "Certificates", href: "/students/certificates", icon: WorkspacePremiumOutlinedIcon },
      { label: "Check in", href: "/students/checkin", icon: QrCode2OutlinedIcon },
      { label: "Attendance", href: "/students/attendance", icon: EventAvailableOutlinedIcon },
      { label: "Invoices", href: "/students/invoices", icon: ReceiptLongOutlinedIcon },
      { label: "Leave", href: "/students/leave", icon: EventBusyOutlinedIcon },
      { label: "Mail", href: "/students/mail", icon: MailOutlineIcon },
      { label: "Messages", href: "/students/messages", icon: ChatBubbleOutlineOutlinedIcon },
      { label: "Notifications", href: "/students/notifications", icon: NotificationsOutlinedIcon },
      { label: "Profile & Security", href: "/students/profile", icon: AccountCircleOutlinedIcon },
    ],
  },
  staff: {
    key: "staff",
    label: "Staff",
    description: "Teacher / staff portal",
    icon: BadgeOutlinedIcon,
    accent: "#EB6834",
    nav: [
      { label: "Overview", href: "/staff", icon: DashboardOutlinedIcon },
      { label: "Classes", href: "/staff/classes", icon: ClassOutlinedIcon },
      { label: "Calendar", href: "/staff/calendar", icon: CalendarMonthOutlinedIcon },
      { label: "Gradebook", href: "/staff/gradebook", icon: AssignmentOutlinedIcon },
      { label: "Leave", href: "/staff/leave", icon: EventBusyOutlinedIcon },
      { label: "Mail", href: "/staff/mail", icon: MailOutlineIcon },
      { label: "Messages", href: "/staff/messages", icon: ChatBubbleOutlineOutlinedIcon },
      { label: "Notifications", href: "/staff/notifications", icon: NotificationsOutlinedIcon },
    ],
  },
  guardian: {
    key: "guardian",
    label: "Guardian",
    description: "Parent / guardian portal",
    icon: FamilyRestroomOutlinedIcon,
    accent: "#F59E0B",
    nav: [
      { label: "Overview", href: "/guardian", icon: DashboardOutlinedIcon },
      { label: "Calendar", href: "/guardian/calendar", icon: CalendarMonthOutlinedIcon },
      { label: "Mail", href: "/guardian/mail", icon: MailOutlineIcon },
      { label: "Notifications", href: "/guardian/notifications", icon: NotificationsOutlinedIcon },
    ],
  },
};

export const personaList = Object.values(personas);

export function personaFromPath(path: string): Persona | undefined {
  const segment = path.split("/").filter(Boolean)[0];
  return personaList.find((p) => p.nav[0].href.split("/")[1] === segment);
}

/**
 * Best-effort mapping from a signed-in account's roles (`Me.roles`, free-
 * text role names from `lms-api`'s RBAC) to one of this app's console
 * personas, for where to land a user right after login. Not an RBAC
 * decision — each screen still checks its own required permission.
 *
 * A student or guardian account has no `role_assignments` row at all (only
 * staff accounts go through RBAC — see `structure_and_rbac.sql`'s system
 * roles), so `roles` is empty for both and can't tell them apart on its
 * own. `hasLinkedStudents` is the tiebreaker: pass whether `GET
 * /v1/me/students` came back non-empty (the landing page's login handler
 * only needs to check this when no staff role matched). It defaults to
 * `false` so every existing call site that only has `roles` keeps working.
 */
export function personaForRoles(roles: string[], hasLinkedStudents = false): PersonaKey {
  const lower = roles.map((r) => r.toLowerCase());
  if (lower.some((r) => r === "owner" || r === "admin" || r.startsWith("admin@"))) {
    return "organization";
  }
  if (lower.some((r) => r === "teacher" || r.startsWith("teacher@"))) {
    return "staff";
  }
  if (lower.some((r) => r === "student")) {
    return "students";
  }
  if (hasLinkedStudents) {
    return "guardian";
  }
  // No RBAC role matched: a plain tenant account (student, or a guardian
  // with no linked students yet) rather than platform staff — this screen
  // never signs a real platform-staff session in anyway (that's
  // /platform-login's own separate auth domain), so "students" is the
  // sensible default, not "provisioner".
  return "students";
}
