# Security policy

Modern LMS stores information about schools, staff, students and their
families, including children. Security reports are taken seriously, and we
are grateful to anyone who reports a problem responsibly.

## Reporting a vulnerability

**Please do not report security problems in public issues, pull requests or
discussions.**

Report them privately instead, through the repository's
**Security → Report a vulnerability** page (private vulnerability
reporting). Only the maintainers can see these reports.

Please include:

- what the problem is, and what an attacker could do with it;
- the steps to reproduce it, or a proof of concept;
- the affected part of the system (service, endpoint, page) and the
  version or commit you tested;
- any ideas you have for a fix.

## What happens next

| When | What |
|---|---|
| Within 3 days | We confirm that we received your report. |
| Within 10 days | We tell you whether we could reproduce it, and our plan. |
| When it is fixed | We release the fix, and credit you in the changelog unless you prefer not to be named. |

Please give us a reasonable time to fix the problem before you disclose it
publicly. We will agree a disclosure date with you.

## Supported versions

The project has no numbered releases yet. Security fixes are made on the
`main` branch only.

## Scope

In scope: the code in this repository, including the backend services, the
web app, the Docker images and the Compose stack.

Not in scope:

- The development defaults in `infra/docker/` (for example
  `mlmsadmin` / `mlmspassword`). They are documented as unsafe for real use,
  and the services refuse to start in production with development secrets.
- Problems in third-party services or dependencies that we don't control.
  Please report those to their own maintainers. Tell us too, if Modern LMS
  is affected.
- Denial-of-service attacks that only work with very large traffic.

## Safe harbour

We will not take action against anyone who reports a vulnerability in good
faith, follows this policy, avoids harming real users' data and privacy,
and does not test against systems they don't own.
