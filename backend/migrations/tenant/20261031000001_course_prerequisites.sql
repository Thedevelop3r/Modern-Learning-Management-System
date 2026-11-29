-- Course-level registration prerequisites (PLAN.md §9.4's own P1 bullet:
-- "prerequisites"), distinct from the lesson-level prerequisites
-- `lessons.prerequisite_lesson_id` already covers (P0, within one course's
-- own content). This one gates *enrolling* in a course at all: a student
-- must have `completed` an enrolment in the prerequisite course before
-- they can be added to a section of this one (enforced in
-- `enrollments.rs`'s `insert_enrollment`, shared by direct staff
-- enrolment, CSV import and an approved add-request).

ALTER TABLE courses
    ADD COLUMN prerequisite_course_id uuid REFERENCES courses (id) ON DELETE SET NULL,
    ADD CONSTRAINT courses_prerequisite_not_self
        CHECK (prerequisite_course_id IS NULL OR prerequisite_course_id <> id);
