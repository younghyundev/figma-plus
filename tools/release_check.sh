#!/bin/sh
# Prepares the Release workflow's dry run for the version in Cargo.toml.
# Writes version= and, while that version is not published yet, notes= with
# release-notes/<version>.md, which must exist and not be empty.
# Needs gh with GH_TOKEN and GITHUB_REPOSITORY. Publishing happens only on
# the release Mac with release.sh.
set -eu

repo=${GITHUB_REPOSITORY:?}
out=${GITHUB_OUTPUT:-/dev/stdout}

version=$(awk -F'"' '/^\[/ { pkg = ($0 == "[package]") } pkg && /^version *=/ { print $2; exit }' Cargo.toml)
if ! printf '%s\n' "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$'; then
    echo "::error::Invalid package version in Cargo.toml"
    exit 1
fi
tag="v$version"
echo "version=$version" >> "$out"

# Published only when a release, not a draft or prerelease, has all three files.
names=$(gh api --paginate "repos/$repo/releases" \
    --jq ".[] | select((.draft | not) and (.prerelease | not) and .tag_name == \"$tag\") | .assets[] | select(.state == \"uploaded\") | .name")
complete=true
for name in "figma-plus-$version-universal.dmg" SHA256SUMS.txt latest.json; do
    printf '%s\n' "$names" | grep -Fxq "$name" || complete=false
done
if $complete; then
    echo "$tag is published; release notes are not required"
    exit 0
fi

notes="release-notes/$version.md"
if [ ! -f "$notes" ] || [ ! -r "$notes" ] || ! grep -q '[^[:space:]]' "$notes"; then
    echo "::error::Expected readable, non-empty $notes for unpublished $tag"
    exit 1
fi
echo "notes=$notes" >> "$out"
