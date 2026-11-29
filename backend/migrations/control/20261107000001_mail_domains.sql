-- Sending-domain verification for organisation transactional email
-- (PLAN.md §4.9's own decision: "transactional email via SES on the
-- school's domain" -- "school adds DKIM CNAMEs + SPF include + DMARC;
-- falls back to [the platform's own address] until verified"). One row per
-- organisation: it adds a domain, gets DNS records to publish, and once
-- they all verify, outgoing account/password emails switch from the
-- platform's shared address to no-reply@{domain}.

CREATE TABLE mail_domains (
    id                  uuid PRIMARY KEY,
    organization_id     uuid NOT NULL UNIQUE REFERENCES organizations(id),
    domain              text NOT NULL,
    status              text NOT NULL DEFAULT 'pending_verification'
                        CHECK (status IN ('pending_verification', 'verified', 'failed')),
    -- A per-organisation random value published in the DKIM TXT record's
    -- own `p=` position -- a placeholder, not a real DKIM public key (see
    -- `mail_domains.rs`'s own module doc comment for why).
    dkim_selector       text NOT NULL,
    dkim_token          text NOT NULL,
    check_error         text,
    verified_at         timestamptz,
    last_checked_at     timestamptz,
    created_at          timestamptz NOT NULL DEFAULT now(),
    updated_at          timestamptz NOT NULL DEFAULT now()
);
