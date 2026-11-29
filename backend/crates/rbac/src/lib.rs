//! Role-based access control with scopes (PLAN.md §8).
//!
//! - **Permissions** are fine-grained strings defined here ([`PERMISSIONS`]).
//! - **Roles** are named bundles of permissions stored in each tenant database;
//!   system roles are seeded by migrations and custom roles are created by
//!   admins. The wildcard [`ALL`] grants every permission.
//! - **Assignments** give a user a role at a scope. An organisation-wide
//!   assignment applies everywhere; a campus or department assignment applies
//!   only to resources inside it.
//!
//! Checks run in the service layer with [`allows`].

use serde::Serialize;
use uuid::Uuid;

/// Grants every permission (organisation owner).
pub const ALL: &str = "*";

/// Permission keys used by services.
pub mod keys {
    pub const ORG_SETTINGS_MANAGE: &str = "org.settings.manage";
    pub const ORG_STRUCTURE_VIEW: &str = "org.structure.view";
    pub const ORG_STRUCTURE_MANAGE: &str = "org.structure.manage";
    pub const ROLE_VIEW: &str = "role.view";
    pub const ROLE_MANAGE: &str = "role.manage";
    pub const ROLE_ASSIGN: &str = "role.assign";
    pub const USER_VIEW: &str = "user.view";
    pub const USER_MANAGE: &str = "user.manage";
    pub const AUDIT_VIEW: &str = "audit.view";
    pub const STUDENT_ADMIT: &str = "student.admit";
    pub const ADMISSIONS_REVIEW: &str = "admissions.review";
    pub const ACADEMICS_MANAGE: &str = "academics.manage";
    pub const ENROLLMENT_MANAGE: &str = "enrollment.manage";
    pub const COURSE_CONTENT_MANAGE: &str = "course.content.manage";
    pub const LIVE_SESSION_HOST: &str = "live_session.host";
    pub const ASSESSMENT_MANAGE: &str = "assessment.manage";
    pub const GRADE_EDIT: &str = "grade.edit";
    pub const RESULTS_REVIEW: &str = "results.review";
    pub const RESULTS_PUBLISH: &str = "results.publish";
    pub const ATTENDANCE_MARK: &str = "attendance.mark";
    pub const REPORT_VIEW: &str = "report.view";
    pub const FINANCE_MANAGE: &str = "finance.manage";
    pub const ANNOUNCEMENT_MANAGE: &str = "announcement.manage";
    pub const LEAVE_MANAGE: &str = "leave.manage";
    pub const CHAT_MODERATE: &str = "chat.moderate";
    pub const LIBRARY_MANAGE: &str = "library.manage";
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct PermissionInfo {
    pub key: &'static str,
    /// Heading the permission is listed under in role editors.
    pub group: &'static str,
    pub description: &'static str,
}

const fn permission(
    key: &'static str,
    group: &'static str,
    description: &'static str,
) -> PermissionInfo {
    PermissionInfo {
        key,
        group,
        description,
    }
}

/// Every permission a role may contain.
pub const PERMISSIONS: &[PermissionInfo] = &[
    permission(
        keys::ORG_SETTINGS_MANAGE,
        "Organisation",
        "Edit the organisation profile, branding and settings",
    ),
    permission(
        keys::ORG_STRUCTURE_VIEW,
        "Organisation",
        "View campuses and departments",
    ),
    permission(
        keys::ORG_STRUCTURE_MANAGE,
        "Organisation",
        "Create, edit and delete campuses and departments",
    ),
    permission(keys::AUDIT_VIEW, "Organisation", "View the audit log"),
    permission(
        keys::ROLE_VIEW,
        "People",
        "View roles and their permissions",
    ),
    permission(
        keys::ROLE_MANAGE,
        "People",
        "Create, edit and delete custom roles",
    ),
    permission(keys::ROLE_ASSIGN, "People", "Assign roles to people"),
    permission(
        keys::USER_VIEW,
        "People",
        "View staff, students and guardians",
    ),
    permission(
        keys::USER_MANAGE,
        "People",
        "Create, edit and suspend accounts and reset passwords",
    ),
    permission(
        keys::STUDENT_ADMIT,
        "Admissions",
        "Admit students and generate their accounts",
    ),
    permission(
        keys::ADMISSIONS_REVIEW,
        "Admissions",
        "Review online applications and decide on them",
    ),
    permission(
        keys::ACADEMICS_MANAGE,
        "Academics",
        "Manage programs, courses, terms and sections",
    ),
    permission(
        keys::ENROLLMENT_MANAGE,
        "Academics",
        "Enrol students and approve add/drop",
    ),
    permission(
        keys::COURSE_CONTENT_MANAGE,
        "Teaching",
        "Create and edit course content",
    ),
    permission(
        keys::LIVE_SESSION_HOST,
        "Teaching",
        "Schedule and host live classes",
    ),
    permission(
        keys::ASSESSMENT_MANAGE,
        "Teaching",
        "Create assignments, quizzes and exams",
    ),
    permission(keys::GRADE_EDIT, "Teaching", "Enter and edit grades"),
    permission(
        keys::RESULTS_REVIEW,
        "Teaching",
        "Review and approve a section's submitted results",
    ),
    permission(
        keys::RESULTS_PUBLISH,
        "Teaching",
        "Give final approval and publish a section's results",
    ),
    permission(keys::ATTENDANCE_MARK, "Teaching", "Mark attendance"),
    permission(keys::REPORT_VIEW, "Reports", "View analytics and reports"),
    permission(
        keys::FINANCE_MANAGE,
        "Finance",
        "Manage fee structures and invoices",
    ),
    permission(
        keys::ANNOUNCEMENT_MANAGE,
        "Communication",
        "Post and delete announcements",
    ),
    permission(
        keys::LEAVE_MANAGE,
        "Attendance",
        "Approve or reject leave requests",
    ),
    permission(
        keys::CHAT_MODERATE,
        "Communication",
        "Review reported direct messages and remove them",
    ),
    permission(
        keys::LIBRARY_MANAGE,
        "Library",
        "Manage the library catalogue and issue or return items",
    ),
];

pub fn is_known(permission: &str) -> bool {
    PERMISSIONS.iter().any(|info| info.key == permission)
}

/// Where a role assignment applies (the `scope_type` column).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScopeType {
    Organization,
    Campus,
    Department,
    Program,
    Course,
    Section,
}

impl ScopeType {
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "organization" => ScopeType::Organization,
            "campus" => ScopeType::Campus,
            "department" => ScopeType::Department,
            "program" => ScopeType::Program,
            "course" => ScopeType::Course,
            "section" => ScopeType::Section,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            ScopeType::Organization => "organization",
            ScopeType::Campus => "campus",
            ScopeType::Department => "department",
            ScopeType::Program => "program",
            ScopeType::Course => "course",
            ScopeType::Section => "section",
        }
    }
}

/// Permissions a user holds at one scope (one role assignment).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grant {
    pub scope_type: ScopeType,
    /// `None` for organisation-wide assignments.
    pub scope_id: Option<Uuid>,
    pub permissions: Vec<String>,
}

impl Grant {
    fn has(&self, permission: &str) -> bool {
        self.permissions
            .iter()
            .any(|granted| granted == ALL || granted == permission)
    }

    fn covers(&self, resource: &Resource) -> bool {
        match (self.scope_type, self.scope_id) {
            (ScopeType::Organization, _) => true,
            (ScopeType::Campus, Some(id)) => resource.campus == Some(id),
            (ScopeType::Department, Some(id)) => resource.department == Some(id),
            (ScopeType::Program, Some(id)) => resource.program == Some(id),
            (ScopeType::Course, Some(id)) => resource.course == Some(id),
            (ScopeType::Section, Some(id)) => resource.section == Some(id),
            _ => false,
        }
    }
}

/// Where a resource sits in the organisation, from the top down. Organisation-
/// level resources leave every field empty.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Resource {
    pub campus: Option<Uuid>,
    pub department: Option<Uuid>,
    pub program: Option<Uuid>,
    pub course: Option<Uuid>,
    pub section: Option<Uuid>,
}

impl Resource {
    pub const ORGANIZATION: Resource = Resource {
        campus: None,
        department: None,
        program: None,
        course: None,
        section: None,
    };

    /// A resource placed in a campus and department only.
    pub const fn unit(campus: Option<Uuid>, department: Option<Uuid>) -> Resource {
        Resource {
            campus,
            department,
            ..Resource::ORGANIZATION
        }
    }
}

/// Whether any grant gives `permission` over `resource`.
pub fn allows(grants: &[Grant], permission: &str, resource: &Resource) -> bool {
    grants
        .iter()
        .any(|grant| grant.has(permission) && grant.covers(resource))
}

/// Whether `permission` is granted at any scope (to decide what to show in
/// clients; requests are still checked against the specific resource).
pub fn holds_anywhere(grants: &[Grant], permission: &str) -> bool {
    grants.iter().any(|grant| grant.has(permission))
}

/// Every permission granted at any scope, with the wildcard expanded.
pub fn effective_permissions(grants: &[Grant]) -> Vec<&'static str> {
    PERMISSIONS
        .iter()
        .map(|info| info.key)
        .filter(|key| holds_anywhere(grants, key))
        .collect()
}

/// Whether `actor` holds, at some scope, every permission `target` holds, so
/// managing the target's account (suspending it, resetting its password)
/// can't be used to gain access the actor lacks. Only a wildcard holder
/// covers another wildcard holder.
pub fn covers_all(actor: &[Grant], target: &[Grant]) -> bool {
    let has_wildcard = |grants: &[Grant]| {
        grants
            .iter()
            .any(|grant| grant.permissions.iter().any(|p| p == ALL))
    };
    (has_wildcard(actor) || !has_wildcard(target))
        && effective_permissions(target)
            .into_iter()
            .all(|permission| holds_anywhere(actor, permission))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grant(scope_type: ScopeType, scope_id: Option<Uuid>, permissions: &[&str]) -> Grant {
        Grant {
            scope_type,
            scope_id,
            permissions: permissions.iter().map(|p| (*p).to_owned()).collect(),
        }
    }

    #[test]
    fn catalogue_keys_are_unique_and_known() {
        for (index, info) in PERMISSIONS.iter().enumerate() {
            assert!(is_known(info.key));
            assert!(
                PERMISSIONS[index + 1..]
                    .iter()
                    .all(|other| other.key != info.key),
                "duplicate {}",
                info.key
            );
        }
        assert!(
            !is_known(ALL),
            "the wildcard is not assignable as a permission"
        );
        assert!(!is_known("course.delete_everything"));
    }

    #[test]
    fn organisation_grants_apply_everywhere() {
        let campus = Uuid::now_v7();
        let grants = [grant(
            ScopeType::Organization,
            None,
            &[keys::ORG_STRUCTURE_VIEW],
        )];
        assert!(allows(
            &grants,
            keys::ORG_STRUCTURE_VIEW,
            &Resource::ORGANIZATION
        ));
        let inside = Resource::unit(Some(campus), None);
        assert!(allows(&grants, keys::ORG_STRUCTURE_VIEW, &inside));
        assert!(!allows(&grants, keys::ORG_STRUCTURE_MANAGE, &inside));
    }

    #[test]
    fn scoped_grants_apply_only_inside_their_scope() {
        let science = Uuid::now_v7();
        let arts = Uuid::now_v7();
        let campus = Uuid::now_v7();
        let grants = [grant(
            ScopeType::Department,
            Some(science),
            &[keys::ACADEMICS_MANAGE],
        )];

        let in_science = Resource::unit(Some(campus), Some(science));
        let in_arts = Resource::unit(Some(campus), Some(arts));
        assert!(allows(&grants, keys::ACADEMICS_MANAGE, &in_science));
        assert!(!allows(&grants, keys::ACADEMICS_MANAGE, &in_arts));
        assert!(!allows(
            &grants,
            keys::ACADEMICS_MANAGE,
            &Resource::ORGANIZATION
        ));

        let campus_grants = [grant(ScopeType::Campus, Some(campus), &[keys::USER_VIEW])];
        assert!(allows(&campus_grants, keys::USER_VIEW, &in_arts));
        assert!(!allows(
            &campus_grants,
            keys::USER_VIEW,
            &Resource::ORGANIZATION
        ));
    }

    #[test]
    fn wildcard_grants_everything_and_expands() {
        let owner = [grant(ScopeType::Organization, None, &[ALL])];
        assert!(allows(
            &owner,
            keys::FINANCE_MANAGE,
            &Resource::ORGANIZATION
        ));
        assert_eq!(effective_permissions(&owner).len(), PERMISSIONS.len());

        let teacher = [grant(
            ScopeType::Department,
            Some(Uuid::now_v7()),
            &[keys::GRADE_EDIT, "legacy.permission"],
        )];
        assert_eq!(effective_permissions(&teacher), vec![keys::GRADE_EDIT]);
        assert!(holds_anywhere(&teacher, keys::GRADE_EDIT));
    }

    #[test]
    fn managing_accounts_needs_their_permissions() {
        let owner = [grant(ScopeType::Organization, None, &[ALL])];
        let admin = [grant(
            ScopeType::Organization,
            None,
            &[keys::USER_MANAGE, keys::USER_VIEW],
        )];
        let clerk = [grant(
            ScopeType::Campus,
            Some(Uuid::now_v7()),
            &[keys::USER_VIEW],
        )];
        let nobody: [Grant; 0] = [];

        assert!(covers_all(&owner, &owner));
        assert!(covers_all(&owner, &admin));
        assert!(!covers_all(&admin, &owner), "only owners manage owners");
        assert!(covers_all(&admin, &clerk));
        assert!(!covers_all(&clerk, &admin));
        assert!(covers_all(&clerk, &nobody));
    }

    #[test]
    fn section_course_and_program_grants_stay_inside() {
        let (department, course, section, other_section, program) = (
            Uuid::now_v7(),
            Uuid::now_v7(),
            Uuid::now_v7(),
            Uuid::now_v7(),
            Uuid::now_v7(),
        );
        let in_section = Resource {
            course: Some(course),
            section: Some(section),
            ..Resource::unit(None, Some(department))
        };
        let in_other_section = Resource {
            section: Some(other_section),
            ..in_section
        };
        let course_level = Resource {
            section: None,
            ..in_section
        };

        let teacher = [grant(
            ScopeType::Section,
            Some(section),
            &[keys::GRADE_EDIT],
        )];
        assert!(allows(&teacher, keys::GRADE_EDIT, &in_section));
        assert!(!allows(&teacher, keys::GRADE_EDIT, &in_other_section));
        assert!(!allows(&teacher, keys::GRADE_EDIT, &course_level));

        let coordinator = [grant(ScopeType::Course, Some(course), &[keys::GRADE_EDIT])];
        assert!(allows(&coordinator, keys::GRADE_EDIT, &in_section));
        assert!(allows(&coordinator, keys::GRADE_EDIT, &in_other_section));
        assert!(!allows(
            &coordinator,
            keys::GRADE_EDIT,
            &Resource::unit(None, Some(department))
        ));

        let hod = [grant(
            ScopeType::Department,
            Some(department),
            &[keys::GRADE_EDIT],
        )];
        assert!(allows(&hod, keys::GRADE_EDIT, &in_other_section));

        let program_lead = [grant(
            ScopeType::Program,
            Some(program),
            &[keys::REPORT_VIEW],
        )];
        let program_resource = Resource {
            program: Some(program),
            ..Resource::unit(None, Some(department))
        };
        assert!(allows(&program_lead, keys::REPORT_VIEW, &program_resource));
        assert!(!allows(&program_lead, keys::REPORT_VIEW, &in_section));
        assert!(
            !allows(
                &[grant(ScopeType::Section, None, &[keys::GRADE_EDIT])],
                keys::GRADE_EDIT,
                &in_section
            ),
            "a scoped grant without an id covers nothing"
        );
    }

    #[test]
    fn scope_types_round_trip() {
        for scope in [
            ScopeType::Organization,
            ScopeType::Campus,
            ScopeType::Department,
            ScopeType::Program,
            ScopeType::Course,
            ScopeType::Section,
        ] {
            assert_eq!(ScopeType::parse(scope.as_str()), Some(scope));
        }
        assert_eq!(ScopeType::parse("planet"), None);
    }
}
