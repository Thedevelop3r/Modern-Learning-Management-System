-- Control database: organisations (tenants), their allocated resources,
-- custom domains and the provisioning job queue (PLAN.md §4.3–§4.5, §4.8).

CREATE TABLE organizations (
    id              uuid PRIMARY KEY,
    slug            text NOT NULL UNIQUE,
    name            text NOT NULL,
    kind            text NOT NULL CHECK (kind IN ('school', 'college', 'university')),
    country_code    char(2) NOT NULL,
    timezone        text NOT NULL,
    default_locale  text NOT NULL,
    plan            text NOT NULL DEFAULT 'free',
    status          text NOT NULL DEFAULT 'provisioning'
                    CHECK (status IN ('provisioning', 'active', 'suspended', 'failed')),
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now()
);

-- Resources allocated to a tenant. Holds no student data.
CREATE TABLE tenant_resources (
    tenant_id                  uuid PRIMARY KEY REFERENCES organizations (id) ON DELETE CASCADE,
    region                     text NOT NULL,
    database_host              text NOT NULL,
    database_port              integer NOT NULL,
    database_name              text NOT NULL UNIQUE,
    database_role              text NOT NULL UNIQUE,
    -- Encrypted with the platform secrets key (see mlms-secrets).
    database_password_sealed   text NOT NULL,
    bucket                     text NOT NULL UNIQUE,
    created_at                 timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE domains (
    hostname     text PRIMARY KEY,
    tenant_id    uuid NOT NULL REFERENCES organizations (id) ON DELETE CASCADE,
    is_primary   boolean NOT NULL DEFAULT false,
    status       text NOT NULL DEFAULT 'pending_verification'
                 CHECK (status IN ('pending_verification', 'verified', 'active', 'misconfigured')),
    verified_at  timestamptz,
    created_at   timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX domains_tenant_id_idx ON domains (tenant_id);
CREATE UNIQUE INDEX domains_one_primary_per_tenant ON domains (tenant_id) WHERE is_primary;

-- Durable queue consumed by the provisioner. Rows are inserted in the same
-- transaction as the organisation, so a signup can never be lost.
CREATE TABLE provisioning_jobs (
    id            uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL REFERENCES organizations (id) ON DELETE CASCADE,
    kind          text NOT NULL CHECK (kind IN ('provision')),
    -- Transient inputs (e.g. the first admin's password hash); cleared on success.
    payload       jsonb NOT NULL DEFAULT '{}'::jsonb,
    status        text NOT NULL DEFAULT 'pending'
                  CHECK (status IN ('pending', 'running', 'succeeded', 'failed')),
    attempts      integer NOT NULL DEFAULT 0,
    last_error    text,
    run_after     timestamptz NOT NULL DEFAULT now(),
    locked_until  timestamptz,
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX provisioning_jobs_claim_idx ON provisioning_jobs (status, run_after);
