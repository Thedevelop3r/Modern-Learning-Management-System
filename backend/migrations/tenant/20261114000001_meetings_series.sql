-- Recurring meetings (Item 7's own follow-up to PLAN.md §9.6/§10's staff
-- and parent-teacher meetings): occurrences created together by one
-- `repeat_weekly_count > 1` request share a series_id, so cancelling can
-- target just one occurrence (the existing default) or the whole series
-- (`DELETE /v1/meetings/{id}?whole_series=true`). NULL for every meeting
-- created before this, and for any single (non-repeating) meeting.

ALTER TABLE meetings ADD COLUMN series_id uuid;
CREATE INDEX meetings_series_id_idx ON meetings (series_id) WHERE series_id IS NOT NULL;
