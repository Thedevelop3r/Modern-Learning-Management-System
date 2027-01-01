#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

RUN_BACKEND=true
RUN_WEB=true

usage() {
  cat <<'EOF'
Usage: scripts/check.sh [--backend] [--web]

Runs all local verification checks and stops on the first failure.
  --backend   Run only backend checks (cargo fmt, clippy, test)
  --web       Run only web checks (eslint, typecheck, vitest, next build)
  -h, --help  Show this help message
EOF
}

if [[ $# -gt 0 ]]; then
  RUN_BACKEND=false
  RUN_WEB=false
  for arg in "$@"; do
    case "$arg" in
      --backend) RUN_BACKEND=true ;;
      --web) RUN_WEB=true ;;
      -h|--help)
        usage
        exit 0
        ;;
      *)
        echo "Unknown option: $arg" >&2
        usage >&2
        exit 2
        ;;
    esac
  done
fi

if [[ "$RUN_BACKEND" == true ]]; then
  echo "==> Backend: cargo fmt --all --check"
  (cd "$ROOT_DIR/backend" && cargo fmt --all --check)

  echo "==> Backend: cargo clippy --workspace --all-targets -- -D warnings"
  (cd "$ROOT_DIR/backend" && cargo clippy --workspace --all-targets -- -D warnings)

  echo "==> Backend: cargo test --workspace"
  (cd "$ROOT_DIR/backend" && cargo test --workspace)
fi

if [[ "$RUN_WEB" == true ]]; then
  echo "==> Web: npm run lint"
  (cd "$ROOT_DIR/web" && npm run lint)

  echo "==> Web: npm run typecheck"
  (cd "$ROOT_DIR/web" && npm run typecheck)

  echo "==> Web: npm test"
  (cd "$ROOT_DIR/web" && npm test)

  echo "==> Web: npm run build"
  (cd "$ROOT_DIR/web" && npm run build)
fi

echo "==> All requested checks passed."
