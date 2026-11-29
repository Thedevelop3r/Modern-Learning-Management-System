-- Drip/scheduled content release (PLAN.md §9.5's Phase 2 scope): a
-- published lesson can additionally wait until a calendar date before it's
-- visible to anyone without course.content.manage. NULL means available
-- as soon as it's published, same as before this column existed.
ALTER TABLE lessons ADD COLUMN available_from date;
