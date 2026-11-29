# Organization Manual

A practical, honest guide for a tenant organization's admin staff: how to
stand up your workspace, manage staff and students, build out an academic
structure (programs, courses, offerings, sections), and run a new admission
intake. Written against what this platform actually does today, not what's
planned — every step below is checked against the real frontend screens and
backend endpoints in this repository (`web/` and `backend/`), as of this
writing.

Where a capability exists on the backend but has no screen in the
organization console yet, that's called out explicitly, with the endpoint
name, so your team knows it's reachable (by someone comfortable scripting
calls against the documented REST API) rather than missing. Gaps like this
are the actual state of a platform mid-build, and papering over them in a
manual that organizations rely on to run their school would do more harm
than good.

---

## 1. Setting up your organization

### 1.1 Sign up

There is **no self-serve "Create account" screen in the web app yet.**
Organization creation exists as a backend endpoint
(`POST /v1/signup`, in `backend/bins/platform-api/src/signup.rs`) but the
Next.js frontend has no form that calls it. Today, standing up a new
organization means either:

- Someone on your team (or whoever is helping you onboard) calls
  `POST /v1/signup` directly — with the organization's name, subdomain
  ("slug"), kind (`school` / `college` / `university`), country code, time
  zone, default locale (`en`, `ar`, or `ur`), rough size band, and contact
  phone, plus the first admin's name, email and password, and acceptance of
  the Terms of Service and Data Processing Addendum — against the platform
  API's documented OpenAPI schema; or
- The platform operator (the "Provisioner") sets your organization up for
  you directly.

What happens after signup, either way:

1. The organization is created with status `pending_verification` and a
   verification email goes to the admin address you gave.
2. Following that link (`POST /v1/verify-email`) moves the organization to
   `provisioning`: a background job allocates your own tenant database and
   file storage bucket, and creates your admin account.
3. Once that finishes, status becomes `active` and your organization is
   reachable at its own subdomain (`<your-slug>.<platform-domain>`).
4. From then on, your admin signs in at your organization's own login page
   with the email and password given at signup.

If verification never happens, the reserved slug/email is released after
the link expires — so don't delay if you've just signed up.

### 1.2 Sign in and first look around

Staff, teachers, students and guardians each sign in at the same per-tenant
login page but land in a different part of the app (organization admin
console, staff/teacher portal, student portal, guardian portal) based on
their role. The organization admin console is where everything in the rest
of this manual happens, under `/organization/*`.

### 1.3 What the admin console covers today

Students/staff, programs/courses/offerings/sections, timetable, grading
scales, promotion, library, custom fields, certificates & ID cards,
analytics, finance, leave requests, notifications, admissions
(applications/entrance tests/merit lists/funnel), and custom domains plus a sending domain for outgoing mail.
There is no screen yet for creating **departments** or **campuses** as
their own objects — course/program "department scoping" fields exist in
the data model and the API, but the current Programs/Courses forms don't
collect a department, and there's no "Departments" or "Campuses" page to
create one from. In practice, for most single-campus organizations this
doesn't bite: campus/department IDs are optional everywhere they appear.

---

## 2. Managing staff

Organization admin console → **Staff**.

- **Add staff, one at a time**: first name, last name, job title, and
  optionally a campus, a department, a username/email, and one or more
  roles (each role can be scoped to the whole organization, a campus, or a
  department — e.g. "teacher" scoped to one department, or "admissions
  officer" scoped organization-wide).
- Creating a staff member returns a **temporary password, shown once** —
  write it down or share it with the staff member immediately; it isn't
  stored anywhere you can get back to later. They should change it on
  first sign-in.
- **No edit screen**: once created, a staff record's own fields (name,
  title, campus/department) can't be changed from this screen. Roles are
  managed separately from wherever role assignment lives in the console.
- **No bulk import UI**: the backend has a full CSV bulk-import endpoint
  for staff (`backend/bins/lms-api/src/staff_import.rs` — upload a CSV,
  get back per-row success/failure), but the organization console has no
  button that calls it. For onboarding a large staff roster in one go
  today, that endpoint has to be called directly (e.g. with a small script
  or an API client) rather than through the UI.

## 3. Managing students

Organization admin console → **Students**.

- **Admit a student, one at a time**: first name, last name, date of
  birth, and optionally an email. This also returns a **temporary
  password, shown once**, the same as staff.
- **The admission form doesn't currently ask for a program, campus, or
  department**, even though the student record (and the underlying
  `AdmitStudentBody` API) supports all three (`program_id`, `campus_id`,
  `department_id`). A student admitted through this screen is **not**
  automatically placed into a program/level. If you need a newly admitted
  student tied to a program from day one, that currently has to be done by
  calling the admission API directly with those fields set, or by some
  other process your team scripts — the UI alone won't do it yet.
- **No bulk import UI** either, for the same reason as staff: the backend
  has a CSV student-import endpoint
  (`backend/bins/lms-api/src/student_import.rs`, including guardian-linking
  for minors) with no frontend screen calling it yet.
- From the Students table you can, per student: manage custom fields,
  download their report card/transcript, and manage certificates — all
  real, working screens.
- Minors needing a guardian account with recorded consent aren't handled
  by the admission form either — flagged directly in the form's own
  helper text today.

## 4. Building your academic structure

The data model, back to front, is:

```
Program  →  Program Level (semester/year/grade)  →  promotion rules
Course   →  Offering (= one course, one term)  →  Section (the bookable class)
```

**Courses are not nested inside Programs** in this model. A Course is an
organization-wide definition (code, title, credit hours, optional
prerequisite) that exists independently of any one program — closer to how
a real registrar's course catalog works, where "CS301 — Data Structures"
is one catalog entry that several different degree programs might draw on,
rather than being owned by one of them. A Program only defines the
**levels** (semesters) a student moves through and the GPA rules for
moving between them; which courses "belong" to a given degree is a matter
of which Offerings and Sections you create for that cohort each term, not
a constraint the system enforces for you.

### 4.1 Programs and levels

Organization admin console → **Programs**: add a program with a code
(e.g. `BSSE`) and a name (e.g. "BS Software Engineering"). Programs are
organization-wide — the create form doesn't currently offer scoping one to
a single department.

Organization admin console → **Promotion**: pick a program, then add its
**levels** in order — e.g. "Semester 1" through "Semester 8" for an 8-
semester degree, each with a sequence number (1–8). This is also where you:

- Set a **promotion rule** per level (minimum CGPA to promote, and
  optional thresholds for distinction/probation).
- **Run promotion** for a level against a specific term: the system
  evaluates every active student currently at that level against the
  rule and reports, per student, their CGPA at evaluation and the
  outcome (promoted to the next level, held back, etc.).

### 4.2 Courses — the worked example: BS Software Engineering's 48 courses

Organization admin console → **Courses**.

**How they're created:** one at a time, through "Add course" — code,
title, and credit hours (department scoping and prerequisites aren't
collected by this form yet, though both exist in the data model and the
API). For a full BS Software Engineering catalog, that means **48
individual "Add course" submissions** — there is no bulk/CSV upload for
courses today, and no scripted import endpoint for them either (unlike
students and staff, courses have no import endpoint on the backend at
all). If your curriculum is already written down (a spreadsheet of course
codes, titles and credit hours from your curriculum committee), the
fastest path today is still manual entry through this form, course by
course — or having someone on your team script `POST /v1/courses` calls
once per row from that spreadsheet, which is possible since it's a plain
documented REST endpoint, but is an engineering task, not something the
console itself offers yet.

**How they're updated:** they aren't — **there is no edit/update screen or
endpoint for a course's own fields** (title, credit hours, prerequisite)
once created. If a course's credit hours change, or its title needs
fixing, the only options today are: delete it and recreate it (which drops
its history — offerings and sections referencing it would need to be
recreated too), or live with the discrepancy until an edit capability is
added. Plan your course codes and titles carefully before entering all 48
— getting them right the first time avoids this.

**How they're "uploaded":** see above — not currently possible through the
UI, and there's no backend bulk-import endpoint for courses to script
against either (contrast with students/staff, which do have one).

**How they're "assigned":** a course on its own isn't assigned to
anything — it just sits in your catalog. What actually puts a course in
front of a specific cohort of students in a specific term is the next two
steps: creating an **Offering** (this course, this term) and then one or
more **Sections** under it (the actual class, with its own capacity).

So, concretely, for an 8-semester, 48-course BS Software Engineering
program (6 courses per semester, say):

1. Enter all 48 courses once, up front, via 48 "Add course" submissions
   (`CS101 — Programming Fundamentals`, `CS102 — Discrete Structures`, …
   through to the capstone courses in semester 8).
2. Create the `BSSE` program and its 8 levels (Semester 1–8) once, as
   above.
3. **Every term**, for whichever semester's cohort is currently active,
   create an **Offering** per course that semester's students need this
   term (Organization admin console → Courses → "Course offerings" → Add
   offering: pick the course, pick the term).
4. Under each Offering, add one or more **Sections** (its own "Sections"
   icon in the offerings table) — e.g. "Section A", capacity 40 — one per
   actual class you're running (multiple sections let you split a large
   cohort, or run morning/evening sections of the same course).

### 4.3 Terms and academic years

Terms (e.g. "Fall 2026") are read from `/v1/academic-years` wherever the
console needs to pick one (offerings, promotion, finance, documents). The
frontend only reads this list — **there's no screen to create an academic
year or term**, even though offerings and promotion depend on one
existing. Today, academic years/terms have to already exist in the
database before you can create offerings against them; getting a new term
into the system is another one of the gaps that currently needs a direct
API or database action rather than a console button.

### 4.4 Enrolling students into sections

This is the biggest gap in the current console, worth stating plainly: **there
is no screen anywhere — organization, staff, or student — that actually
enrolls a student into a section.** The backend is fully built for it:

- `POST` an enrollment directly (`enroll_student`, in
  `backend/bins/lms-api/src/enrollments.rs`), with prerequisite checking.
- Bulk-import enrollments from a CSV (`import_enrollments`, same file).
- A self-service **enrollment request** flow — a student requests a
  section, staff approve or reject it (`create_enrollment_request` /
  `approve_enrollment_request` / `reject_enrollment_request`).
- Drop or complete an enrollment.

None of these have a frontend screen calling them yet. A student's
**Enrollments** page (`/students/enrollments`) only *reads*
`GET /v1/me/enrollments` — it shows what they're already enrolled in, with
no way to request a new one from there. Until this UI exists, getting a
cohort of students into their semester's sections is an API-only operation
your team has to script per term.

### 4.5 Assigning teachers

There's no `teacher_id`/"assign teacher" field on a Section in the current
data model or frontend. Staff are connected to the classes they teach
through their **role scope** (a "teacher" role scoped to a department or
campus when they're created, under Staff), not through a direct
section-level assignment — so whatever a teacher sees as "their classes"
in the staff/teacher portal is driven by that scoping, not by a per-section
roster you set elsewhere.

---

## 5. Opening a new admission intake (Fall / Spring)

"Opening an intake" isn't a single button — it's the combination of a few
things above, run at the right time each term:

1. **Make sure the term exists.** Fall/Spring terms come from
   `/v1/academic-years`; as covered in §4.3, creating a new one isn't a
   console action today, so this has to be confirmed/created ahead of time
   (currently by direct database/API action).
2. **Open the admissions funnel** (Organization admin console →
   Admissions): this part *is* fully built, with public applications
   coming in through the no-account `/apply` form, entrance test scheduling
   and scoring, a merit list per program, and a funnel view of where every
   application sits.
3. **Accept applicants.** Accepting an application
   (`POST /v1/applications/{id}/accept`) is what actually creates the
   student account and returns their temporary password — this is the real
   "admit" path for anyone who came in through the public application
   form, distinct from the manual "Admit student" button in §3 (which is
   for admitting someone outside that funnel, e.g. a transfer).
4. **Create that term's offerings and sections** for whichever program
   levels are starting or continuing (§4.2, step 3–4) — e.g. Semester 1
   offerings/sections for the incoming Fall cohort, and Semester 3, 5, 7
   offerings/sections for continuing BSSE students who were promoted at
   the end of the previous term.
5. **Run promotion** for continuing cohorts (§4.1) before or as the new
   term opens, so students land in the right level before you create that
   level's offerings.
6. **Enroll students into their sections.** As covered in §4.4, this is
   currently API-only — plan for it as a scripted step each term, not a
   console click.

### What a newly admitted student actually sees

Once a student's account exists (via either admission path above) and they
sign in for the first time with their temporary password:

- **The student overview page (`/students`) currently shows placeholder
  demo data**, not the signed-in student's real information — it's wired
  to a static mock dataset ("Zoya", "Grade 5", fixed stats and
  enrollments), not to any backend query. This is worth knowing before you
  demo the platform to a new student or parent: the landing dashboard
  isn't live yet.
- Every other student screen I verified calls the real backend and will
  correctly show nothing/empty states for a brand-new student until data
  exists: **Enrollments** (empty until someone enrolls them in a section —
  see §4.4), **Grades/GPA/transcript**, **calendar**, **exams/quizzes**,
  **library**, **certificates**, **QR check-in**, **invoices**, **leave
  requests**, **notifications**, and **live sessions** (join flow,
  including the waiting-room).
- In short: a new student's first login today will mostly show empty
  states everywhere except their own profile/account — because, per §4.4,
  nothing in the current UI puts them into a section automatically. Set
  expectations with new students (and their parents) accordingly until
  that enrollment step is either scripted for them in advance or the
  enrollment UI ships.

---

## 6. Quick reference: what has a console screen today

| Area | Create | Update | Delete | Bulk import |
|---|---|---|---|---|
| Staff | ✅ (one at a time) | ❌ | ❌ | ❌ (API only) |
| Students | ✅ (one at a time, no program/campus) | ❌ | ❌ | ❌ (API only) |
| Programs | ✅ | ❌ | ✅ | — |
| Program levels | ✅ | ❌ | ✅ | — |
| Promotion rules | ✅ (upsert) | ✅ (upsert) | — | — |
| Courses | ✅ (one at a time) | ❌ | ✅ | ❌ (no endpoint at all) |
| Offerings | ✅ | ❌ | ✅ | — |
| Sections | ✅ | ❌ | ✅ | — |
| Academic years/terms | ❌ (read-only list) | ❌ | ❌ | — |
| Enrollments | ❌ (no UI at all) | — | — | ❌ (API only) |
| Admissions (apply → accept) | ✅ (full flow) | ✅ | — | — |
| Organization signup | ❌ (API only) | — | — | — |

If your rollout plan depends on any ❌ above, budget for either a direct
API/script step or for that screen to ship before you need it — this table
is the honest current state, not the eventual one.
