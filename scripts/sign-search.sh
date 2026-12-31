#!/usr/bin/env bash
# Writes temp/search/searxng.json, which names the pack from scripts/build-search.sh and carries the signature that Riggy asks for. Needs the private key in SEARCH_KEY, as PEM; the public one is crates/infrastructure/src/search_engines/pack.pub.
set -euo pipefail
cd "$(dirname "$0")/../temp/search"
pack="$(ls searxng-*-x86_64.tar.zst)"
version="${pack#searxng-}"
version="${version%-x86_64.tar.zst}"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
# Exactly these bytes are signed, so they travel as one string.
jq -cnj --arg version "$version" --argjson size "$(stat -c %s "$pack")" --arg sha256 "$(sha256sum "$pack" | cut -d' ' -f1)" '{program: "searxng", format: 1, $version, $size, $sha256}' >"$work/list"
openssl pkeyutl -sign -rawin -inkey <(printf '%s\n' "$SEARCH_KEY") -in "$work/list" -out "$work/signature"
jq -n --rawfile pack "$work/list" --arg signature "$(od -An -v -tx1 "$work/signature" | tr -d ' \n')" '{$pack, $signature}' >searxng.json
echo "Signed: $pack"
