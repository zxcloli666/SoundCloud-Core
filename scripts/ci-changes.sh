#!/usr/bin/env bash
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"

emit() {
  if [ -n "${GITHUB_OUTPUT:-}" ]; then
    echo "run=$1" >> "$GITHUB_OUTPUT"
  else
    echo "run=$1"
  fi
}

base=""
if [ "${GITHUB_EVENT_NAME:-}" = "pull_request" ] && [ -n "${BASE_SHA:-}" ]; then
  base="$BASE_SHA"
elif [ -n "${BEFORE_SHA:-}" ] && [ "$BEFORE_SHA" != "0000000000000000000000000000000000000000" ]; then
  base="$BEFORE_SHA"
fi

if [ -z "$base" ]; then
  emit true
  exit 0
fi

if ! git cat-file -e "$base^{commit}" 2>/dev/null; then
  git fetch --no-tags --depth=1 origin "$base" 2>/dev/null || { emit true; exit 0; }
fi

is_version_only_toml() {
  local f=$1
  # sc-chat-ffi exposes CARGO_PKG_VERSION at runtime, so its version bump matters.
  [ "$f" = "crates/sc-chat-ffi/Cargo.toml" ] && return 1
  local non_ver
  non_ver=$(git diff -U0 "$base" HEAD -- "$f" | awk '
    /^(\+\+\+|---|@@|diff |index )/ { next }
    /^[+-][[:space:]]*version[[:space:]]*=[[:space:]]*"[^"]*"[[:space:]]*$/ { next }
    /^[+-]/ { found = 1 }
    END { print found + 0 }
  ')
  [ "$non_ver" -eq 0 ]
}

is_version_only_lock() {
  local f=$1
  local non_ver
  non_ver=$(git diff -U0 "$base" HEAD -- "$f" | awk '
    /^(\+\+\+|---|@@|diff |index )/ { next }
    /^[+-]version = "[^"]*"$/ { next }
    /^[+-]/ { found = 1 }
    END { print found + 0 }
  ')
  [ "$non_ver" -eq 0 ]
}

changed=false
while IFS= read -r f; do
  [ -n "$f" ] || continue
  case "$f" in
    *.md|docs/*) continue ;;
    Cargo.toml|crates/*/Cargo.toml)
      if is_version_only_toml "$f"; then
        echo "skip version-only change: $f"
        continue
      fi
      changed=true
      break
      ;;
    Cargo.lock)
      if is_version_only_lock "$f"; then
        echo "skip version-only change: $f"
        continue
      fi
      changed=true
      break
      ;;
    *)
      changed=true
      break
      ;;
  esac
done < <(git diff --name-only "$base" HEAD)

emit "$changed"
