-- Platform staff roles (PLAN.md §9.13): `admin` can invite/suspend staff and
-- suspend/reactivate organisations; `support` can only read the console.

ALTER TABLE platform_staff
    ADD COLUMN role text NOT NULL DEFAULT 'admin' CHECK (role IN ('admin', 'support'));
