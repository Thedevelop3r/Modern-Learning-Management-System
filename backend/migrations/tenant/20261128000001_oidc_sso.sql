-- Per-organisation OpenID Connect (Google Workspace, Microsoft 365, etc.)
-- SSO configuration and short-lived PKCE/CSRF state rows.
CREATE TABLE oidc_providers (
    singleton      boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    enabled        boolean NOT NULL DEFAULT false,
    display_name   text NOT NULL DEFAULT 'Single Sign-On',
    issuer_url     text NOT NULL DEFAULT '',
    client_id      text NOT NULL DEFAULT '',
    client_secret  text NOT NULL DEFAULT '',
    redirect_uri   text NOT NULL DEFAULT '',
    updated_at     timestamptz NOT NULL DEFAULT now()
);

INSERT INTO oidc_providers (singleton) VALUES (true) ON CONFLICT DO NOTHING;

CREATE TABLE oidc_states (
    state         text PRIMARY KEY,
    nonce         text NOT NULL,
    code_verifier text NOT NULL,
    created_at    timestamptz NOT NULL DEFAULT now(),
    expires_at    timestamptz NOT NULL
);

CREATE INDEX oidc_states_expires_idx ON oidc_states (expires_at);
