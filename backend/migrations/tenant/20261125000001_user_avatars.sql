-- User profile photo object key and content type in tenant object storage.
ALTER TABLE users
    ADD COLUMN avatar_key text,
    ADD COLUMN avatar_content_type text;
