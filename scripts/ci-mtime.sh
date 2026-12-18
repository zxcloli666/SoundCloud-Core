#!/usr/bin/env bash
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"

BASE_CRATES="sc-api sc-app sc-audio sc-auth sc-cache sc-chat-runtime sc-chat-wire sc-diag sc-fingerprint sc-i18n sc-model sc-net sc-notify sc-pay-card sc-player sc-rpc sc-settings sc-store"

stamp=.ci/sha
old=200001010000

touch_paths() {
  if [ "$#" -eq 0 ]; then return 0; fi
  git ls-files -z -- "$@" | xargs -0 -r touch -h
}

diff_touch() {
  local sha=$1
  shift
  if [ "$#" -eq 0 ]; then return 0; fi
  if ! git cat-file -e "$sha^{commit}" 2>/dev/null && ! git fetch --no-tags --depth=1 origin "$sha" 2>/dev/null; then
    touch_paths "$@"
    echo "all"
    return 0
  fi
  local count
  count=$(git diff --name-only --diff-filter=d "$sha" HEAD -- "$@" | wc -l | tr -d ' ')
  if [ "$count" -gt 0 ]; then
    git diff --name-only --diff-filter=d -z "$sha" HEAD -- "$@" | xargs -0 -r touch -h
  fi
  echo "$count"
}

restore_layered() {
  git ls-files -z | xargs -0 touch -h -t "$old"

  local base_list=() ws_list=() p name is_base c
  for c in $BASE_CRATES; do
    base_list+=("crates/$c")
  done
  while IFS= read -r p; do
    [ -n "$p" ] || continue
    name=${p#crates/}
    is_base=false
    for c in $BASE_CRATES; do
      if [ "$name" = "$c" ]; then
        is_base=true
        break
      fi
    done
    [ "$is_base" = true ] || ws_list+=("$p")
  done < <(git ls-tree --name-only HEAD crates/)

  local l kind sha changed
  for l in base ws; do
    kind=$(cat ".ci/layers/$l.kind" 2>/dev/null || true)
    if [ "$kind" = exact ]; then
      echo "layer $l: exact key hit, 0 files touched"
      continue
    fi
    sha=$(cat ".ci/layers/$l.sha" 2>/dev/null || true)
    if [ "$l" = base ]; then
      if [ -n "$sha" ]; then
        changed=$(diff_touch "$sha" "${base_list[@]}")
        echo "layer base: built at ${sha:0:12}, $changed files changed"
      else
        touch_paths "${base_list[@]}"
        echo "layer base: cold, touched all"
      fi
    else
      if [ -n "$sha" ]; then
        changed=$(diff_touch "$sha" "${ws_list[@]}")
        echo "layer ws: built at ${sha:0:12}, $changed files changed"
      else
        touch_paths "${ws_list[@]}"
        echo "layer ws: cold, touched all"
      fi
    fi
  done
}

case ${1:-} in
  restore)
    if [ -f .ci/layers/active ]; then
      restore_layered
      exit 0
    fi
    if [ ! -f "$stamp" ]; then
      echo "no stamp, every file stays new"
      exit 0
    fi
    sha=$(cat "$stamp")
    if ! git cat-file -e "$sha^{commit}" 2>/dev/null && ! git fetch --no-tags --depth=1 origin "$sha"; then
      echo "cannot fetch $sha, every file stays new"
      exit 0
    fi
    git ls-files -z | xargs -0 touch -h -t "$old"
    git diff --name-only --diff-filter=d -z "$sha" HEAD | xargs -0 -r touch -h
    echo "cache built at ${sha:0:12}, $(git diff --name-only "$sha" HEAD | wc -l | tr -d ' ') files changed since"
    ;;
  stamp)
    if [ "${2:-}" = success ]; then
      mkdir -p .ci
      git rev-parse HEAD > "$stamp"
    else
      rm -f "$stamp"
    fi
    ;;
  *)
    echo "usage: ci-mtime.sh restore | stamp <build outcome>" >&2
    exit 2
    ;;
esac
