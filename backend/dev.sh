#!/usr/bin/env bash
#
# Starts the full backend stack (control migration, then platform-api,
# provisioner, lms-api, media-sfu, tenant migration) each in its own
# WezTerm tab. Assumes `docker compose -f infra/docker/compose.yaml up -d`
# is already running (Postgres/PgBouncer on 6432, etc. -- see
# infra/docker/.env.example).
#
# MLMS_AUTH__JWT_SECRET and MLMS_SECRETS__ENCRYPTION_KEY are dev-only and
# regenerated on every run (fine for a throwaway local stack -- nothing
# persists across restarts that needs them to stay stable). Set them in
# your own shell first if you want them to stick.

set -e

BACKEND_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

JWT_SECRET="${MLMS_AUTH__JWT_SECRET:-$(openssl rand -base64 32)}"
ENCRYPTION_KEY="${MLMS_SECRETS__ENCRYPTION_KEY:-$(openssl rand -hex 32)}"
BOOTSTRAP_EMAIL="${MLMS_PLATFORM_AUTH__BOOTSTRAP_EMAIL:-admin@modernlms.internal}"
BOOTSTRAP_PASSWORD="${MLMS_PLATFORM_AUTH__BOOTSTRAP_PASSWORD:-admin-admin}"
CONTROL_DATABASE_URL="${MLMS_CONTROL_DATABASE__URL:-postgresql://mlms:mlms@localhost:6432/mlms_control}"

echo "Starting Modern LMS backend..."
echo "Backend directory: $BACKEND_DIR"

cd "$BACKEND_DIR"

wezterm start \
  --cwd "$BACKEND_DIR" \
  -- bash -lc '
    printf "\033]0;Modern LMS - Control Migration\007"
    echo "========================================"
    echo "  CONTROL DATABASE MIGRATION"
    echo "========================================"
    cargo run --bin migrator -- control
    echo
    echo "Migration finished."
    exec bash
  '

sleep 1

# Find the newly-created WezTerm window and add tabs to it.
WINDOW_ID="$(wezterm cli list --format json | jq -r '.[-1].window_id')"

wezterm cli spawn --window-id "$WINDOW_ID" --cwd "$BACKEND_DIR" -- bash -lc "
  printf '\033]0;Modern LMS - Platform API\007'
  export MLMS_PLATFORM_AUTH__BOOTSTRAP_EMAIL='$BOOTSTRAP_EMAIL'
  export MLMS_PLATFORM_AUTH__BOOTSTRAP_PASSWORD='$BOOTSTRAP_PASSWORD'
  cargo run --bin platform-api
  exec bash
" >/dev/null

wezterm cli spawn --window-id "$WINDOW_ID" --cwd "$BACKEND_DIR" -- bash -lc '
  printf "\033]0;Modern LMS - Provisioner\007"
  cargo run --bin provisioner
  exec bash
' >/dev/null

wezterm cli spawn --window-id "$WINDOW_ID" --cwd "$BACKEND_DIR" -- bash -lc "
  printf '\033]0;Modern LMS - LMS API\007'
  export MLMS_ENVIRONMENT=production
  export MLMS_AUTH__JWT_SECRET='$JWT_SECRET'
  export MLMS_SECRETS__ENCRYPTION_KEY='$ENCRYPTION_KEY'
  export MLMS_CONTROL_DATABASE__URL='$CONTROL_DATABASE_URL'
  cargo run --bin lms-api
  exec bash
" >/dev/null

wezterm cli spawn --window-id "$WINDOW_ID" --cwd "$BACKEND_DIR" -- bash -lc '
  printf "\033]0;Modern LMS - Media SFU\007"
  cargo run --bin media-sfu
  exec bash
' >/dev/null

wezterm cli spawn --window-id "$WINDOW_ID" --cwd "$BACKEND_DIR" -- bash -lc '
  printf "\033]0;Modern LMS - Tenant Migration\007"
  cargo run --bin migrator -- tenants
  exec bash
' >/dev/null

echo "All Modern LMS services started."
