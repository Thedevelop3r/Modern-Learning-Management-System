-- Group chat: the other half of PLAN.md §9.10's "Direct & group chat" P1
-- bullet, left out of the original chat migration deliberately. Reuses
-- the same conversations/conversation_participants/messages tables --
-- a group is just a conversation with 3+ participants, a name, and an
-- owner who can manage membership -- rather than a parallel schema.
ALTER TABLE conversations
    ADD COLUMN kind text NOT NULL DEFAULT 'direct' CHECK (kind IN ('direct', 'group')),
    ADD COLUMN name text,
    ADD COLUMN created_by uuid REFERENCES users (id) ON DELETE SET NULL,
    ADD CONSTRAINT conversations_group_has_name
        CHECK (kind = 'direct' OR (name IS NOT NULL AND length(trim(name)) > 0));
