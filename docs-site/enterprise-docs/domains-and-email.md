---
sidebar_position: 4
title: Domains & email
---

# Domains & email

Two separate things, often confused: serving the **app itself** on your own hostname, and sending **outgoing mail** from your own address. Both need `org.settings.manage`.

## Serving the app on your own domain

By default your organisation is reachable at `{your-slug}.modernlms.app`. To use your own domain (e.g. `lms.yourschool.edu`) instead:

1. Add it: `POST /v1/domains {"hostname": "lms.yourschool.edu"}`. You'll get back a DNS `TXT` record to publish proving you control the domain.
2. Publish that TXT record, plus a `CNAME` (or apex record) pointing the hostname at the platform's routing target.
3. Call the verify endpoint. Once it passes, your domain serves the app with a real TLS certificate, issued automatically.

After that, the platform **periodically re-checks** your domain's DNS in the background. If it fails repeatedly (the default threshold is three consecutive failures), your domain is automatically taken out of service rather than left serving on broken DNS indefinitely — and automatically restored the next time it checks clean, with no action needed from you. If your domain ever stops resolving unexpectedly, check that nothing changed in your DNS zone first.


## Sending outgoing mail from your own address

Separately, you can make the platform's transactional emails (password resets, notifications) come from `no-reply@yourschool.edu` instead of the platform's own shared address:

1. Add your sending domain: `POST /v1/mail-domain {"domain": "yourschool.edu"}`.
2. You'll be given **three** DNS records to publish — all three must verify before mail switches over:
   - **DKIM** — proves your outgoing mail wasn't tampered with. Depending on how the platform operator has configured their mail provider, this is either a genuine managed key pair (real DKIM, taking up to 72 hours to fully propagate) or — on a deployment that hasn't configured that integration — a simpler placeholder check. Ask your platform operator which applies to your deployment if this matters to your mail security posture.
   - **SPF** — authorizes the platform's mail infrastructure to send on your domain's behalf.
   - **DMARC** — your domain's policy for what receiving mail servers should do with mail that fails the above.
3. Call the verify endpoint. Any single record that's missing or wrong comes back with a specific, readable explanation of which one and why — not a generic failure.

Removing your sending domain reverts to the platform's own shared sending address immediately.

## Why two separate systems

Serving the app on your domain and sending mail from your domain are independent capabilities with independent DNS records and independent verification — you can do either without the other. Most organisations that care about their brand do both, but neither requires the other.
