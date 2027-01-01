-- GIN full-text search index on chat messages.
CREATE INDEX messages_body_fts_idx ON messages USING GIN (to_tsvector('simple', body));
