-- SCORM course packages and LTI 1.3 external tool configurations.
CREATE TABLE scorm_packages (
    id          UUID PRIMARY KEY,
    course_id   UUID NOT NULL REFERENCES courses (id) ON DELETE CASCADE,
    title       TEXT NOT NULL CHECK (length(title) BETWEEN 1 AND 200),
    version     TEXT NOT NULL DEFAULT '1.2' CHECK (version IN ('1.2', '2004')),
    storage_key TEXT NOT NULL,
    launch_path TEXT NOT NULL DEFAULT 'index.html',
    created_by  UUID REFERENCES users (id) ON DELETE SET NULL,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX scorm_packages_course_idx ON scorm_packages (course_id, created_at DESC);

CREATE TABLE lti_tools (
    id             UUID PRIMARY KEY,
    name           TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 120),
    client_id      TEXT NOT NULL CHECK (length(client_id) BETWEEN 1 AND 200),
    oidc_login_url TEXT NOT NULL,
    launch_url     TEXT NOT NULL,
    jwks_url       TEXT,
    deployment_id  TEXT NOT NULL,
    enabled        BOOLEAN NOT NULL DEFAULT true,
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);
