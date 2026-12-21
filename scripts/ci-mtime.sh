#!/usr/bin/env bash
set -euo pipefail

export MSYS_NO_PATHCONV=1
export MSYS2_ARG_CONV_EXCL='*'

ROOT=$(git -c safe.directory='*' rev-parse --show-toplevel 2>/dev/null || (cd "$(dirname "$0")/.." && pwd))
cd "$ROOT"

stamp=.ci/sha
old=200001010000

hash12() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum | cut -c1-12
  else
    shasum -a 256 | cut -c1-12
  fi
}

touch_existing() {
  local mode=$1 f batch=()
  while IFS= read -r -d '' f; do
    if [ -e "$f" ] || [ -L "$f" ]; then
      batch+=("$f")
      if [ "${#batch[@]}" -ge 200 ]; then
        if [ "$mode" = old ]; then
          touch -h -t "$old" "${batch[@]}"
        else
          touch -h "${batch[@]}"
        fi
        batch=()
      fi
    fi
  done
  if [ "${#batch[@]}" -gt 0 ]; then
    if [ "$mode" = old ]; then
      touch -h -t "$old" "${batch[@]}"
    else
      touch -h "${batch[@]}"
    fi
  fi
}

touch_paths() {
  if [ "$#" -eq 0 ]; then return 0; fi
  git ls-files -z -- "$@" | touch_existing now
}

crate_hash() {
  local name=$1 dir=$2
  {
    git ls-files -s -- "$dir" | awk -v skip="$dir/Cargo.toml" '$4 != skip { print $2, $4 }'
    if [ -f "$dir/Cargo.toml" ]; then
      if [ "$name" = "sc-chat-ffi" ]; then
        cat "$dir/Cargo.toml"
      else
        awk '
          /^\[/ { sec = $0 }
          sec == "[package]" && /^version *= *"/ { next }
          { print }
        ' "$dir/Cargo.toml"
      fi
    fi
  } | hash12
}

compute_trees() {
  mkdir -p .ci
  local out=.ci/current-trees.tsv tmp=.ci/current-trees.tmp p name h
  : > "$tmp"
  while IFS= read -r p; do
    [ -n "$p" ] || continue
    name=${p#crates/}
    [ -f "$p/Cargo.toml" ] || continue
    h=$(crate_hash "$name" "$p")
    printf '%s\t%s\t%s\n' "$name" "$p" "$h" >> "$tmp"
  done < <(git ls-tree --name-only HEAD crates/ | LC_ALL=C sort)
  mv "$tmp" "$out"
}

restore_per_crate() {
  compute_trees
  git ls-files -z | touch_existing old

  local cached=.ci/layers/crates.crates.tsv
  if [ ! -s "$cached" ]; then
    if [ -f "$stamp" ]; then
      local sha
      sha=$(cat "$stamp")
      if git cat-file -e "$sha^{commit}" 2>/dev/null || git fetch --no-tags --depth=1 origin "$sha" 2>/dev/null; then
        git diff --name-only --diff-filter=d -z "$sha" HEAD | touch_existing now
        echo "crates (legacy stamp ${sha:0:12}): $(git diff --name-only "$sha" HEAD | wc -l | tr -d ' ') files touched"
        return 0
      fi
    fi
    touch_paths crates
    echo "crates: cold, touched all"
    return 0
  fi

  local cached_cnt=0 changed_cnt=0 changed_names=() touch_dirs=() name dir cur prev
  while IFS=$'\t' read -r name dir cur; do
    [ -n "$name" ] || continue
    prev=$(awk -F'\t' -v c="$name" '$1 == c { print $2; exit }' "$cached")
    if [ -n "$prev" ] && [ "$prev" = "$cur" ]; then
      cached_cnt=$((cached_cnt + 1))
    else
      changed_cnt=$((changed_cnt + 1))
      changed_names+=("$name")
      touch_dirs+=("$dir")
    fi
  done < .ci/current-trees.tsv

  if [ "${#touch_dirs[@]}" -gt 0 ]; then
    touch_paths "${touch_dirs[@]}"
  fi
  if [ "$changed_cnt" -eq 0 ]; then
    echo "crates: $cached_cnt cached, 0 changed"
  else
    echo "crates: $cached_cnt cached, $changed_cnt changed (${changed_names[*]})"
  fi
}

case ${1:-} in
  trees)
    compute_trees
    ;;
  restore)
    if [ -f .ci/layers/active ]; then
      restore_per_crate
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
    git ls-files -z | touch_existing old
    git diff --name-only --diff-filter=d -z "$sha" HEAD | touch_existing now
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
    echo "usage: ci-mtime.sh trees | restore | stamp <build outcome>" >&2
    exit 2
    ;;
esac
