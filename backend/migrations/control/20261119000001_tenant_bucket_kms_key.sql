-- Per-tenant bucket encryption key (Item 18, PROGRESS.md's own "Next up"
-- #18): `tenant_resources` has recorded a tenant's bucket name since
-- Phase L, but never the KMS key protecting it -- `ensure_bucket`'s own
-- doc comment has said "Per-tenant encryption keys ... are applied in a
-- later step" the whole time. `NULL` whenever `object_storage.kms` isn't
-- configured (every sandbox this project has run in), in which case the
-- bucket keeps whatever default encryption S3/MinIO/R2 itself applies.

ALTER TABLE tenant_resources ADD COLUMN bucket_kms_key_id text;
