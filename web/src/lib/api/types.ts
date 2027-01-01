/**
 * Shared response/request shapes for the lms-api / platform-api REST
 * contract this client talks to. Hand-authored against the current Rust
 * route handlers (not generated from OpenAPI yet) and kept to the fields
 * each screen actually needs.
 */

export type ProblemDetails = {
  type?: string;
  title?: string;
  status?: number;
  detail?: string;
};

export type TokenResponse = {
  access_token: string;
  token_type: string;
  expires_in: number;
  refresh_token: string;
  refresh_expires_in: number;
};

export type TwoFactorChallenge = {
  challenge: string;
};

export type LoginResponse = TokenResponse | TwoFactorChallenge;

export function isTwoFactorChallenge(response: LoginResponse): response is TwoFactorChallenge {
  return "challenge" in response;
}

export type OrganizationSummary = {
  slug: string;
  name: string;
};

export type Me = {
  id: string;
  email: string | null;
  username: string | null;
  display_name: string;
  must_change_password: boolean;
  two_factor_enabled: boolean;
  two_factor_required: boolean;
  avatar_url?: string | null;
  roles: string[];
  permissions: string[];
  organization: OrganizationSummary;
};

export type StaffMember = {
  user_id: string;
  staff_id: string;
  username: string | null;
  email: string;
  display_name: string;
  first_name: string;
  last_name: string;
  job_title: string | null;
  campus_id: string | null;
  department_id: string | null;
  status: string;
  must_change_password: boolean;
};

export type CreateStaffBody = {
  first_name: string;
  last_name: string;
  job_title?: string;
  campus_id?: string;
  department_id?: string;
  username?: string;
  email?: string;
  roles?: { role: string; scope_type?: string; scope_id?: string }[];
  send_credentials?: boolean;
};

export type CreatedStaff = {
  staff: StaffMember;
  temporary_password: string;
};

export type Student = {
  user_id: string;
  student_id: string;
  username: string | null;
  email: string | null;
  display_name: string;
  first_name: string;
  last_name: string;
  date_of_birth: string | null;
  campus_id: string | null;
  department_id: string | null;
  program_id: string | null;
  current_level_id: string | null;
  status: string;
};

export type AdmitStudentBody = {
  first_name: string;
  last_name: string;
  date_of_birth?: string;
  campus_id?: string;
  department_id?: string;
  program_id?: string;
  username?: string;
  email?: string;
  guardians?: unknown[];
  send_credentials?: boolean;
};

export type AdmittedStudent = {
  student: Student;
  temporary_password: string;
};

export type EnrollmentWithSection = {
  id: string;
  section_id: string;
  student_user_id: string;
  student_id: string;
  display_name: string;
  status: string;
  enrolled_at: string;
  dropped_at: string | null;
  offering_id: string;
  section_code: string;
  course_id: string;
  course_code: string;
  course_title: string;
  term_id: string;
  term_name: string;
};

export type UpcomingClass = {
  section_id: string;
  section_code: string;
  course_code: string;
  course_title: string;
  next_date: string;
  starts_at: string;
  ends_at: string;
  location: string | null;
};

export type PendingGrading = {
  assignment_id: string;
  title: string;
  section_code: string;
  course_code: string;
  pending: number;
};

export type DashboardSummary = {
  unread_announcements: number;
  unread_notifications: number;
  upcoming_classes: UpcomingClass[];
  attendance_rate_30d: number | null;
  pending_grading: PendingGrading[];
  organisation: { active_students: number; active_staff: number; sections: number } | null;
};

export type Submission = {
  id: string;
  assignment_id: string;
  student_user_id: string;
  student_id: string;
  display_name: string;
  text_response: string | null;
  file_name: string | null;
  file_size: number | null;
  content_type: string | null;
  submitted_at: string;
  late: boolean;
  score: number | null;
  feedback: string | null;
  graded_at: string | null;
};

export type GradeBody = {
  score: number;
  feedback?: string;
};

export type GradeBand = {
  min_percent: number;
  max_percent: number;
  label: string;
  grade_points: number | null;
  is_passing: boolean;
  color: string | null;
};

export type GradeBandInput = {
  min_percent: number;
  max_percent: number;
  label: string;
  grade_points?: number;
  is_passing?: boolean;
  color?: string;
};

export type GradeScale = {
  id: string;
  name: string;
  is_default: boolean;
  bands: GradeBand[];
};

export type GradeScaleBody = {
  name: string;
  is_default?: boolean;
  bands: GradeBandInput[];
};

export type RepeatedCoursePolicy = "best" | "latest" | "average";
export type RoundingMode = "nearest" | "up" | "down" | "none";

export type CalculationFormula = {
  id: string;
  name: string;
  is_default: boolean;
  formula: string;
  grace_marks: number;
  repeated_course_policy: RepeatedCoursePolicy;
  rounding_mode: RoundingMode;
  decimal_places: number;
};

export type CalculationFormulaBody = {
  name: string;
  is_default?: boolean;
  formula: string;
  grace_marks?: number;
  repeated_course_policy: RepeatedCoursePolicy;
  rounding_mode: RoundingMode;
  decimal_places?: number;
};

export type TimetablePeriod = {
  id: string;
  section_id: string;
  day_of_week: number;
  starts_at: string;
  ends_at: string;
  location: string | null;
};

export type PeriodBody = {
  day_of_week: number;
  starts_at: string;
  ends_at: string;
  location?: string;
};

export type Course = {
  id: string;
  code: string;
  title: string;
  department_id: string | null;
  credit_hours: number;
  prerequisite_course_id: string | null;
  prerequisite_course_code: string | null;
};

export type CourseBody = {
  code: string;
  title: string;
  department_id?: string;
  credit_hours?: number;
  prerequisite_course_id?: string;
};

export type Offering = {
  id: string;
  course_id: string;
  course_code: string;
  course_title: string;
  department_id: string | null;
  term_id: string;
  term_name: string;
  academic_year_id: string;
  section_count: number;
};

export type OfferingBody = {
  course_id: string;
  term_id: string;
};

export type Section = {
  id: string;
  offering_id: string;
  code: string;
  campus_id: string | null;
  capacity: number | null;
};

export type SectionBody = {
  code: string;
  campus_id?: string;
  capacity?: number;
};

export type ProgramLevel = {
  id: string;
  program_id: string;
  name: string;
  sequence: number;
};

export type ProgramLevelBody = {
  name: string;
  sequence: number;
};

export type PromotionRule = {
  program_level_id: string;
  min_gpa_to_promote: number;
  min_gpa_for_distinction: number | null;
  min_gpa_for_probation: number | null;
};

export type PromotionRuleBody = {
  min_gpa_to_promote: number;
  min_gpa_for_distinction?: number;
  min_gpa_for_probation?: number;
};

export type PromotionRecord = {
  id: string;
  student_user_id: string;
  student_name: string;
  term_id: string;
  term_name: string;
  from_level_id: string;
  from_level_name: string;
  to_level_id: string | null;
  to_level_name: string | null;
  outcome: string;
  cgpa_at_evaluation: number;
};

export type CustomFieldDefinition = {
  id: string;
  /** `staff` or `student`. */
  applies_to: string;
  label: string;
  /** `text`, `number`, `date` or `select`. */
  field_type: string;
  options: string[] | null;
  position: number;
};

export type DefinitionBody = {
  applies_to: string;
  label: string;
  field_type: string;
  options?: string[];
  position?: number;
};

export type CustomFieldWithValue = {
  definition_id: string;
  label: string;
  field_type: string;
  options: string[] | null;
  value: string | null;
};

export type ValueInput = {
  definition_id: string;
  value: string;
};

export type PutValuesBody = {
  values: ValueInput[];
};

export type Program = {
  id: string;
  code: string;
  name: string;
  department_id: string | null;
};

export type ProgramBody = {
  code: string;
  name: string;
  department_id?: string;
};

export type Term = {
  id: string;
  academic_year_id: string;
  name: string;
  starts_on: string;
  ends_on: string;
};

export type AcademicYear = {
  id: string;
  name: string;
  starts_on: string;
  ends_on: string;
  is_current: boolean;
  terms: Term[];
};

export type CalendarEvent = {
  id: string;
  /** `class`, `assignment`, `quiz`, `exam`, `live_session`, `meeting`, or `holiday`. */
  kind: string;
  title: string;
  starts_at: string;
  ends_at: string | null;
  location: string | null;
  course_code: string;
  section_code: string;
};

export type MyExam = {
  id: string;
  section_id: string;
  section_code: string;
  course_code: string;
  course_title: string;
  title: string;
  exam_date: string;
  starts_at: string;
  ends_at: string;
  room: string | null;
  seat_number: string | null;
  extra_minutes: number;
  break_minutes: number;
  effective_ends_at: string;
};

export type TermGpa = {
  term_id: string;
  term_name: string;
  gpa: number;
  credit_hours: number;
};

export type GpaSummary = {
  terms: TermGpa[];
  cgpa: number | null;
  total_credit_hours: number;
};

export type MyAssignment = {
  id: string;
  section_id: string;
  title: string;
  instructions: string | null;
  due_at: string | null;
  max_points: number;
  allow_late: boolean;
  published: boolean;
  category_id: string | null;
  section_code: string;
  course_code: string;
  course_title: string;
  score: number | null;
  submitted: boolean;
};

export type Module = {
  id: string;
  section_id: string;
  title: string;
  position: number;
};

export type LessonKind = "text" | "link" | "file";

export type Lesson = {
  id: string;
  module_id: string;
  title: string;
  kind: LessonKind;
  body: string | null;
  file_name: string | null;
  file_size: number | null;
  content_type: string | null;
  position: number;
  published: boolean;
  /** `YYYY-MM-DD`; `null` means available as soon as it's published. */
  available_from: string | null;
  /** Another lesson in the same section that must be completed first. */
  prerequisite_lesson_id: string | null;
  completed: boolean;
};

export type ModuleWithLessons = Module & { lessons: Lesson[] };

export type ModuleBody = {
  title: string;
  position?: number;
};

export type LessonBody = {
  title: string;
  kind: LessonKind;
  body?: string;
  position?: number;
  published?: boolean;
  available_from?: string;
  prerequisite_lesson_id?: string;
};

export type LibraryItemKind = "book" | "digital";

export type LibraryItem = {
  id: string;
  title: string;
  author: string | null;
  isbn: string | null;
  kind: LibraryItemKind;
  total_copies: number;
  available_copies: number;
  digital_url: string | null;
};

export type ItemBody = {
  title: string;
  author?: string;
  isbn?: string;
  kind: LibraryItemKind;
  /** `book` only; ignored for `digital`. */
  total_copies?: number;
  /** `digital` only; ignored for `book`. */
  digital_url?: string;
};

export type ItemUpdateBody = {
  title: string;
  author?: string;
  isbn?: string;
  total_copies?: number;
  digital_url?: string;
};

export type Loan = {
  id: string;
  item_id: string;
  item_title: string;
  student_user_id: string;
  student_display_name: string;
  issued_at: string;
  due_at: string;
  returned_at: string | null;
  overdue: boolean;
};

export type IssueBody = {
  student_user_id: string;
  /** `YYYY-MM-DD`; defaults to 14 days from now. */
  due_at?: string;
};

export type QuestionKind =
  | "mcq"
  | "multi_select"
  | "true_false"
  | "short_answer"
  | "numeric"
  | "essay"
  | "file_upload";

export type QuestionOption = {
  id: string;
  text: string;
};

export type Question = {
  id: string;
  section_id: string;
  kind: QuestionKind;
  prompt: string;
  options: QuestionOption[] | null;
  correct_options: string[] | null;
  correct_answers: string[] | null;
  correct_number: number | null;
  numeric_tolerance: number;
  default_points: number;
};

export type QuestionBody = {
  kind: QuestionKind;
  prompt: string;
  options?: QuestionOption[];
  correct_options?: string[];
  correct_answers?: string[];
  correct_number?: number;
  numeric_tolerance?: number;
  default_points?: number;
};

export type Quiz = {
  id: string;
  section_id: string;
  title: string;
  instructions: string | null;
  due_at: string | null;
  time_limit_minutes: number | null;
  max_attempts: number | null;
  shuffle_questions: boolean;
  allow_late: boolean;
  published: boolean;
  category_id: string | null;
};

export type QuizBody = {
  title: string;
  instructions?: string;
  due_at?: string;
  time_limit_minutes?: number;
  max_attempts?: number;
  shuffle_questions?: boolean;
  allow_late?: boolean;
  published?: boolean;
  category_id?: string;
};

export type QuizItem = {
  question_id: string;
  kind: QuestionKind;
  prompt: string;
  options: QuestionOption[] | null;
  position: number;
  points: number;
};

export type QuizItemInput = {
  question_id: string;
  points: number;
};

export type RubricCriterion = {
  id: string;
  title: string;
  description: string | null;
  max_points: number;
};

export type Rubric = {
  id: string;
  assignment_id: string;
  title: string;
  criteria: RubricCriterion[];
};

export type RubricCriterionInput = {
  title: string;
  description?: string;
  max_points: number;
};

export type RubricBody = {
  title: string;
  criteria: RubricCriterionInput[];
};

export type CriterionScore = {
  criterion_id: string;
  criterion_title: string;
  max_points: number;
  points: number;
  comment: string | null;
};

export type RubricScoreInput = {
  criterion_id: string;
  points: number;
  comment?: string;
};

export type RubricScoresBody = {
  scores: RubricScoreInput[];
  feedback?: string;
};

export type AttemptQuestion = {
  question_id: string;
  kind: QuestionKind;
  prompt: string;
  options: QuestionOption[] | null;
  points: number;
  correct: boolean | null;
  points_awarded: number | null;
  text_answer: string | null;
  has_file: boolean;
  upload_url: string | null;
};

export type Attempt = {
  id: string;
  quiz_id: string;
  attempt_number: number;
  started_at: string;
  submitted_at: string | null;
  late: boolean;
  score: number | null;
  max_score: number | null;
  questions: AttemptQuestion[];
};

export type AnswerInput = {
  question_id: string;
  selected_options?: string[];
  text_answer?: string;
  number_answer?: number;
  file_name?: string;
  content_type?: string;
  file_size?: number;
};

export type AttemptSummary = {
  id: string;
  student_user_id: string;
  student_id: string;
  display_name: string;
  attempt_number: number;
  submitted_at: string | null;
  late: boolean;
  score: number | null;
  max_score: number | null;
  needs_grading: boolean;
};

export type GradeAnswerBody = {
  points_awarded: number;
};

export type MyQuiz = Quiz & {
  section_code: string;
  course_code: string;
  course_title: string;
  best_score: number | null;
  attempts_used: number;
};

export type DocumentKind = "certificate" | "id_card" | "offer_letter";

export type CertificateTemplate = {
  id: string;
  title: string;
  body: string;
  kind: DocumentKind;
};

export type TemplateBody = {
  title: string;
  body: string;
  kind: DocumentKind;
};

export type TemplateUpdateBody = {
  title: string;
  body: string;
};

export type CertificateIssuance = {
  id: string;
  template_id: string | null;
  rendered_title: string;
  kind: DocumentKind;
  issued_at: string;
};

export type IssueCertificateBody = {
  template_id: string;
};

export type CreateCheckinSessionBody = {
  /** `YYYY-MM-DD`. */
  session_date: string;
};

export type CheckinSession = {
  png: Blob;
  code: string;
  expiresAt: string;
};

export type CheckInBody = {
  code: string;
};

export type CheckInResult = {
  section_id: string;
  session_date: string;
};

export type AtRiskStudent = {
  student_user_id: string;
  student_id: string;
  display_name: string;
  attendance_rate: number | null;
  attendance_flag: boolean;
  missed_submissions: number;
  submissions_flag: boolean;
  grade_trend: number | null;
  grade_flag: boolean;
  flags_triggered: number;
  at_risk: boolean;
};

export type AnalyticsSummary = {
  active_students: number;
  active_staff: number;
  active_sections: number;
  avg_section_size: number | null;
  attendance_rate_30d: number | null;
  total_invoiced: number;
  total_collected: number;
  fee_collection_rate: number | null;
  pending_leave_requests: number;
};

export type CampusAnalytics = {
  campus_id: string | null;
  campus_name: string | null;
  active_students: number;
  active_staff: number;
  active_sections: number;
  avg_section_size: number | null;
  attendance_rate_30d: number | null;
  total_invoiced: number;
  total_collected: number;
  fee_collection_rate: number | null;
  pending_leave_requests: number;
};

export type LeaveRequestState = "pending" | "approved" | "rejected";

export type LeaveRequest = {
  id: string;
  requester_user_id: string;
  requester_name: string;
  campus_id: string | null;
  department_id: string | null;
  starts_on: string;
  ends_on: string;
  reason: string;
  state: LeaveRequestState;
  reviewed_by: string | null;
  reviewed_at: string | null;
  review_note: string | null;
  created_at: string;
};

export type CreateLeaveRequestBody = {
  starts_on: string;
  ends_on: string;
  reason: string;
};

export type RejectLeaveRequestBody = {
  note: string;
};

export type AppNotification = {
  id: string;
  title: string;
  body: string;
  read: boolean;
  created_at: string;
};

export type NotificationPreference = {
  kind: string;
  email: boolean;
  push: boolean;
};

export type SetPreferenceBody = {
  email: boolean;
  push: boolean;
};

export type FeeStructure = {
  id: string;
  program_id: string | null;
  term_id: string;
  category: string;
  amount: number;
  due_on: string;
};

export type FeeStructureBody = {
  program_id?: string;
  term_id: string;
  category: string;
  amount: number;
  due_on: string;
};

export type InvoiceStatus = "pending" | "paid" | "waived";

export type Invoice = {
  id: string;
  student_user_id: string;
  student_name: string;
  student_id: string;
  term_id: string;
  fee_structure_id: string | null;
  description: string;
  amount: number;
  due_on: string;
  status: InvoiceStatus;
  overdue: boolean;
  paid_on: string | null;
  paid_note: string | null;
};

export type InvoiceBody = {
  student_user_id: string;
  term_id: string;
  description: string;
  amount: number;
  due_on: string;
};

export type GeneratedInvoices = {
  created: Invoice[];
};

export type MarkPaidBody = {
  paid_on?: string;
  note?: string;
};

export type DefaulterEntry = {
  student_user_id: string;
  student_name: string;
  student_id: string;
  overdue_count: number;
  overdue_total: number;
};

export type PlatformTokenResponse = {
  access_token: string;
  token_type: string;
  expires_in: number;
  refresh_token: string;
  refresh_expires_in: number;
  session_id: string;
  must_change_password: boolean;
};

export type PlatformStaffRole = "admin" | "support";

export type PlatformMe = {
  id: string;
  email: string;
  display_name: string;
  must_change_password: boolean;
  role: PlatformStaffRole;
};

export type PlatformOrganizationStatus =
  | "pending_verification"
  | "provisioning"
  | "active"
  | "suspended"
  | "failed";

/**
 * Named `Platform*` to avoid colliding with the unrelated, much smaller
 * `OrganizationSummary` above (`Me.organization` — a tenant user's own
 * org, just slug+name) — this is platform-staff's view of a tenant.
 */
export type PlatformOrganizationSummary = {
  id: string;
  slug: string;
  name: string;
  kind: string;
  country_code: string;
  status: PlatformOrganizationStatus;
  region: string | null;
  created_at: string;
};

export type PlatformDomainSummary = {
  hostname: string;
  is_primary: boolean;
  status: string;
};

export type PlatformProvisioningJobSummary = {
  id: string;
  status: string;
  attempts: number;
  last_error: string | null;
  created_at: string;
};

export type PlatformOrganizationDetail = PlatformOrganizationSummary & {
  timezone: string;
  default_locale: string;
  database_host: string | null;
  database_name: string | null;
  bucket: string | null;
  domains: PlatformDomainSummary[];
  recent_provisioning_jobs: PlatformProvisioningJobSummary[];
};

export type SuspendOrganizationBody = {
  reason: string;
};

export type PlatformOrganizationUsage = {
  student_count: number;
  staff_count: number;
  storage_bytes: number;
  live_sessions_this_month: number;
  live_minutes_this_month: number;
};

export type ImpersonateOrganizationBody = {
  user: string;
  reason: string;
};

export type ImpersonatedUser = {
  id: string;
  display_name: string;
  email: string | null;
  username: string | null;
};

export type ImpersonationToken = {
  access_token: string;
  token_type: string;
  expires_in: number;
  user: ImpersonatedUser;
};

export type SupportNote = {
  id: string;
  staff_id: string | null;
  staff_name: string | null;
  note: string;
  created_at: string;
};

export type AddSupportNoteBody = {
  note: string;
};

export type SubmitApplicationBody = {
  program_id: string;
  first_name: string;
  last_name: string;
  date_of_birth?: string;
  email: string;
  phone?: string;
  guardian_name?: string;
  guardian_email?: string;
  guardian_phone?: string;
};

export type SubmittedApplication = {
  id: string;
};

export type ApplicationStatus = "submitted" | "under_review" | "accepted" | "rejected" | "withdrawn";

export type ApplicationSummary = {
  id: string;
  program_id: string;
  program_code: string;
  program_name: string;
  first_name: string;
  last_name: string;
  email: string;
  status: ApplicationStatus;
  submitted_at: string;
  /** The admission-portal account it came from; `null` for an anonymous application. */
  applicant_id: string | null;
  /** The applicant signed up with a development fake inbox. */
  uses_fake_email: boolean;
};

export type ApplicationDocument = {
  id: string;
  file_name: string;
  file_size: number;
  content_type: string;
  uploaded_at: string;
};

export type ApplicationDetail = ApplicationSummary & {
  date_of_birth: string | null;
  phone: string | null;
  guardian_name: string | null;
  guardian_email: string | null;
  guardian_phone: string | null;
  review_notes: string | null;
  decided_at: string | null;
  student_user_id: string | null;
  entrance_test_date: string | null;
  entrance_test_starts_at: string | null;
  entrance_test_ends_at: string | null;
  entrance_test_room: string | null;
  entrance_test_score: number | null;
  documents: ApplicationDocument[];
  /** Answers to the portal's own questions, in the form's order. */
  answers: { label: string; value: string }[];
};

export type UpdateApplicationStatusBody = {
  status: "under_review" | "rejected";
  notes?: string;
};

export type EntranceTestBody = {
  test_date: string;
  starts_at: string;
  ends_at: string;
  room?: string;
};

export type EntranceTestScoreBody = {
  score: number;
};

export type MeritListEntry = {
  application_id: string;
  first_name: string;
  last_name: string;
  entrance_test_score: number;
  status: ApplicationStatus;
  rank: number;
};

export type AdmissionsFunnel = {
  total: number;
  submitted: number;
  under_review: number;
  accepted: number;
  rejected: number;
  withdrawn: number;
  conversion_rate: number | null;
};

export type ProgramFunnel = {
  program_id: string;
  program_code: string;
  program_name: string;
  total: number;
  submitted: number;
  under_review: number;
  accepted: number;
  rejected: number;
  conversion_rate: number | null;
};

export type AcceptApplicationBody = {
  campus_id?: string;
  department_id?: string;
  username?: string;
  send_credentials?: boolean;
};

export type PendingMigration = {
  version: number;
  description: string;
};

export type DatabaseMigrationStatus = {
  applied_count: number;
  known_count: number;
  pending: PendingMigration[];
};

export type TenantBehind = {
  organization_id: string;
  name: string;
  pending_count: number;
};

export type MigrationsDashboard = {
  control: DatabaseMigrationStatus;
  tenants_behind: TenantBehind[];
  tenants_checked: number;
  tenants_unreachable: number;
  tenants_not_provisioned: number;
  oldest_check: string | null;
};

export type DomainDnsRecord = {
  type: "TXT" | "CNAME";
  name: string;
  value: string;
  purpose: "ownership" | "routing";
};

export type CustomDomain = {
  hostname: string;
  status: string;
  is_primary: boolean;
  verified_at: string | null;
  last_checked_at: string | null;
  check_error: string | null;
  dns_records: DomainDnsRecord[];
};

export type AddDomainBody = {
  hostname: string;
};

export type UpdateDomainBody = {
  is_primary: boolean;
};

export type MailDomainDnsRecord = {
  type: "TXT" | "CNAME";
  name: string;
  value: string;
};

export type MailDomain = {
  domain: string;
  status: string;
  check_error: string | null;
  dns_records: MailDomainDnsRecord[];
};

export type AddMailDomainBody = {
  domain: string;
};

export type LiveSession = {
  id: string;
  section_id: string;
  title: string;
  starts_at: string;
  ends_at: string;
  recording_enabled: boolean;
  lobby_enabled: boolean;
};

export type LiveSessionWithSection = LiveSession & {
  section_code: string;
  course_code: string;
  course_title: string;
};

export type LiveSessionBody = {
  title: string;
  starts_at: string;
  ends_at: string;
  recording_enabled?: boolean;
  lobby_enabled?: boolean;
};

export type LiveRole = "host" | "viewer";

export type IceServer = {
  urls: string[];
  username?: string;
  credential?: string;
};

export type JoinRoomResponse = {
  room: string;
  role: LiveRole;
  token: string;
  expires_in: number;
  signalling_url: string;
  ice_servers: IceServer[];
  participation_id: string;
};

export type JoinLiveSessionOutcome =
  | { kind: "ready"; room: JoinRoomResponse }
  | { kind: "pending" };

export type LiveSessionCohost = {
  user_id: string;
  display_name: string;
};

export type AddCohostBody = {
  user_id: string;
};

export type WaitingParticipant = {
  user_id: string;
  display_name: string;
  requested_at: string;
};

export type ConversationKind = "direct" | "group";

export type Conversation = {
  id: string;
  kind: ConversationKind;
  other_user_id: string | null;
  display_name: string;
  created_by: string | null;
  last_message_body: string | null;
  last_message_at: string | null;
  unread_count: number;
};

export type StartConversationBody = {
  recipient_user_id?: string;
  participant_user_ids?: string[];
  name?: string;
};

export type ChatMessage = {
  id: string;
  conversation_id: string;
  sender_user_id: string;
  sender_display_name: string;
  body: string;
  created_at: string;
};

export type SendMessageBody = {
  body: string;
};

export type ChatParticipant = {
  user_id: string;
  display_name: string;
};

export type AddChatParticipantBody = {
  user_id: string;
};

export type MessageReportStatus = "open" | "resolved";

export type MessageReport = {
  id: string;
  conversation_id: string;
  message_id: string | null;
  sender_user_id: string;
  sender_display_name: string;
  reporter_user_id: string;
  reporter_display_name: string;
  message_body: string;
  reason: string;
  status: MessageReportStatus;
  action_taken: string | null;
  created_at: string;
};

export type ReportMessageBody = {
  reason: string;
};

export type ResolveReportBody = {
  /** `dismiss` or `delete_message`. */
  action: "dismiss" | "delete_message";
};

/**
 * A guardian's own view of one linked student's attendance — same shape
 * as `AttendanceRecordWithSection` on the staff/admin side, just reached
 * through `/v1/guardian/students/{id}/attendance` instead.
 */
export type GuardianAttendanceRecord = {
  id: string;
  section_id: string;
  session_date: string;
  student_user_id: string;
  student_id: string;
  display_name: string;
  status: string;
  note: string | null;
  marked_at: string;
  section_code: string;
  course_code: string;
  course_title: string;
};

export type Stroke = {
  id: string;
  author_user_id: string;
  /** Whatever shape the drawing tool produces — opaque to the server. */
  data: unknown;
};

export type StrokeBody = {
  data: unknown;
};

export type PollOption = {
  text: string;
  votes: number;
};

export type Poll = {
  id: string;
  session_id: string;
  question: string;
  is_open: boolean;
  options: PollOption[];
  /** The caller's own choice, if they've voted. */
  my_vote: number | null;
};

export type PollBody = {
  question: string;
  options: string[];
};

export type VoteBody = {
  option_index: number;
};

export type BreakoutAssignment = {
  user_id: string;
  display_name: string;
  room_number: number;
};

export type BreakoutAssignmentInput = {
  user_id: string;
  room_number: number;
};

export type SetBreakoutAssignmentsBody = {
  assignments: BreakoutAssignmentInput[];
};

export type IdeLanguage = "c" | "cpp" | "python" | "java";

export type IdeDocument = {
  session_id: string;
  language: IdeLanguage;
  code: string;
  stdin: string;
  last_stdout: string | null;
  last_stderr: string | null;
  last_exit_code: number | null;
  last_run_at: string | null;
};

export type IdeDocumentBody = {
  language: IdeLanguage;
  code: string;
  stdin?: string;
};

export type GuardianAnnouncement = {
  id: string;
  /** `organization`, `department` or `section`. */
  scope_type: string;
  scope_id: string | null;
  scope_label: string | null;
  title: string;
  body: string;
  created_by_name: string;
  created_at: string;
  read: boolean;
};
