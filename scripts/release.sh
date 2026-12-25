#!/usr/bin/env bash
# Makes a release as doc/release.md describes: bumps the version, builds and checks the AppImage, pins it for Nix, commits and tags, pushes main and the tag, and creates a draft GitHub release with the files. Publishing the draft stays manual; .github/workflows/nix-release.yml then checks the Nix package.
#   scripts/release.sh X.Y.Z --pre        a pre-release, which GitHub does not offer as the latest one
#   scripts/release.sh X.Y.Z              a full release
#   scripts/release.sh X.Y.Z --dry-run    builds and checks the AppImage, then puts the release files back; no commit, tag, push or release
# The notes come from temp/release/notes-X.Y.Z.md if present, else a placeholder to edit on GitHub.
set -euo pipefail
cd "$(dirname "$0")/.."
RELEASE_FILES=(Cargo.toml Cargo.lock nix/release.json)

die() { echo "release: $*" >&2; exit 1; }
step() { echo; echo "== $*"; }

version="${1:-}"
kind=--latest
dry_run=0
case "${2:-}" in
  "") ;;
  --pre) kind=--prerelease ;;
  --dry-run) dry_run=1 ;;
  *) die "unknown option $2" ;;
esac
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "usage: $0 X.Y.Z [--pre | --dry-run]"
tag="v$version"
appimage="Riggy-$version-x86_64.AppImage"
out="$PWD/temp/release"

step "Checks before building"
[ "$(git rev-parse --abbrev-ref HEAD)" = main ] || die "not on main"
git fetch --quiet --tags origin main
[ "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)" ] || die "main differs from origin/main; push or pull first"
! git rev-parse -q --verify "refs/tags/$tag" >/dev/null || die "tag $tag exists already"
# Only the files this script writes may be changed, so a run that failed halfway can start again.
dirty="$(git status --porcelain | awk '{print $2}' | grep -vxF -f <(printf '%s\n' "${RELEASE_FILES[@]}") || true)"
[ -z "$dirty" ] || die "uncommitted changes outside the release files: $dirty"
[ -f assets/private/rooms/control_deck.pck ] || die "the room is missing; scripts/build-room.sh makes it"
command -v docker >/dev/null || die "docker is missing"
command -v gh >/dev/null || die "gh is missing"

step "Bump to $version"
sed -i "0,/^version = \".*\"$/s//version = \"$version\"/" Cargo.toml
grep -qx "version = \"$version\"" Cargo.toml || die "could not set the version in Cargo.toml"
nix develop -c cargo metadata --format-version 1 >/dev/null

step "Check the code"
nix develop -c scripts/check.sh

step "Build the AppImage"
rm -f "$out/$appimage" "$out/$appimage.zsync" "$out/SHA256SUMS"
scripts/build-appimage.sh
[ -f "$out/$appimage" ] && [ -f "$out/$appimage.zsync" ] || die "a build output is missing in temp/release"

step "Check the AppImage in other distributions"
scripts/check-appimage.sh "$out/$appimage"

if [ "$dry_run" = 1 ]; then
  git checkout -- "${RELEASE_FILES[@]}"
  echo
  echo "Dry run done: the AppImage for $version builds and passes the checks (in temp/release). Nothing was committed or pushed."
  exit 0
fi

step "Pin the AppImage for Nix"
printf '{\n  "version": "%s",\n  "hash": "%s"\n}\n' "$version" "$(nix hash file "$out/$appimage")" >nix/release.json

step "Commit, tag and push"
git add -- "${RELEASE_FILES[@]}"
git commit --quiet -m ":bookmark: Bump version to $version" -- "${RELEASE_FILES[@]}"
git tag -a "$tag" -m "Riggy $version"
git log --oneline -1
git push origin HEAD:main "$tag"

step "Draft release"
cd "$out"
sha256sum "$appimage" >SHA256SUMS
if [ -f "notes-$version.md" ]; then notes=(--notes-file "notes-$version.md"); else notes=(--notes "Release notes still to be written."); fi
gh release create "$tag" --draft --verify-tag "$kind" --title "Riggy $version" "${notes[@]}" "$appimage" "$appimage.zsync" SHA256SUMS
echo
echo "Done. Check the notes and publish the draft on GitHub; the workflow Nix release then checks the Nix package."
