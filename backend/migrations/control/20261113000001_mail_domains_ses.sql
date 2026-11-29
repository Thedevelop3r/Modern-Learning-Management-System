-- Real Amazon SES domain identity support for sending-domain verification
-- (mail_domains.rs's own Item 6: closes the "no real DKIM key pair" gap its
-- module doc comment named). When SES issues real Easy DKIM tokens at
-- `add_mail_domain` time, they're stored here instead of the scaffold
-- `dkim_selector`/`dkim_token` pair, and `into_mail_domain()` renders them
-- as three real CNAME records instead of the scaffold's single TXT one.
-- NULL means SES wasn't configured when this domain was added (every
-- pre-existing row, and every new one added without an SES credential) --
-- the scaffold `dkim_selector`/`dkim_token` columns are unaffected and stay
-- in use for those.

ALTER TABLE mail_domains ADD COLUMN dkim_tokens text[];
