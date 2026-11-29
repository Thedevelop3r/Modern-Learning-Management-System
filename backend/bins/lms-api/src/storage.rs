//! Shared helpers for tenant object storage (course content, submissions).

use crate::AppState;
use crate::authz::Access;
use crate::tenant::Tenant;

/// The signed-in user's tenant bucket (PLAN.md §5).
pub(crate) fn bucket_name(state: &AppState, access: &Access) -> String {
    mlms_storage::tenant_bucket_name(
        &state.object_storage.bucket_prefix,
        access.user.tenant.record.context.tenant_id,
    )
}

/// A public (unauthenticated) caller's tenant bucket, resolved from the
/// `Tenant` extractor rather than a signed-in `Access` -- e.g. an
/// admissions applicant uploading a document has no session at all.
pub(crate) fn bucket_name_for_tenant(state: &AppState, tenant: &Tenant) -> String {
    mlms_storage::tenant_bucket_name(
        &state.object_storage.bucket_prefix,
        tenant.record.context.tenant_id,
    )
}

/// Strips path separators from a client-supplied file name before it
/// becomes part of an object key.
pub(crate) fn safe_file_name(file_name: &str) -> String {
    file_name
        .chars()
        .map(|c| if matches!(c, '/' | '\\') { '_' } else { c })
        .collect()
}
