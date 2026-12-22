#!/bin/sh
set -eu

usage() {
    echo "Usage: sh release.sh [--commit <rev>] [--skip-smoke] [--notes <file>] [--publish [--skip-existing]] [--legacy-feed]" >&2
    exit 2
}

rev=HEAD
smoke=true
publish=false
legacy=false
skip_existing=false
notes=
while [ "$#" -gt 0 ]; do
    case "$1" in
        --commit|--notes)
            case "${2:-}" in ''|--*) usage ;; esac
            if [ "$1" = --commit ]; then rev=$2; else notes=$2; fi
            shift ;;
        --skip-smoke) smoke=false ;;
        --legacy-feed) legacy=true ;;
        --skip-existing) skip_existing=true ;;
        --publish) publish=true ;;
        *) usage ;;
    esac
    shift
done

case "$notes" in
    ''|/*) ;;
    *) notes="$PWD/$notes" ;;
esac
root=$(git rev-parse --show-toplevel)
cd "$root"

step="create temporary directory"
tmp=
mount=
cleanup() {
    status=$?
    trap - EXIT HUP INT TERM
    if [ "$status" -ne 0 ]; then
        echo "Release failed: $step (exit $status)" >&2
    fi
    # A mounted volume cannot be removed, even if attach was interrupted.
    if [ -n "$mount" ] && [ -d "$mount" ] && ! rmdir "$mount" 2>/dev/null; then
        hdiutil detach "$mount" || hdiutil detach -force "$mount" || {
            echo "Cannot detach $mount; keeping $tmp" >&2
            exit 1
        }
    fi
    if [ -n "$tmp" ]; then rm -rf "$tmp"; fi
    exit "$status"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
tmp=$(mktemp -d)
mount="$tmp/mount"
src="$tmp/source"
export PATH="$HOME/.cargo/bin:$PATH"
unset RUSTUP_TOOLCHAIN

if $skip_existing && ! $publish; then usage; fi
if $publish; then
    step="cannot refresh origin/main"
    git fetch --no-tags origin +refs/heads/main:refs/remotes/origin/main
fi

step="cannot resolve commit $rev"
commit=$(git rev-parse --verify --end-of-options "$rev^{commit}")
step="cannot extract $commit"
mkdir "$src"
git archive -o "$tmp/source.tar" "$commit"
tar -xf "$tmp/source.tar" -C "$src"
step="invalid package version in Cargo.toml at $commit"
version=$(awk '
    /^\[/ { package_section = ($1 == "[package]") }
    package_section && /^version[[:space:]]*=/ { split($0, fields, "\""); print fields[2]; exit }
' "$src/Cargo.toml")
printf '%s\n' "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$'
tag="v$version"
echo "Preparing figma-plus $tag from $commit"

if $publish; then
    step="$commit is not on origin/main"
    git merge-base --is-ancestor "$commit" refs/remotes/origin/main
    step="cannot check remote tag $tag"
    remote_tag=$(git ls-remote --tags origin "refs/tags/$tag")
    if [ -n "$remote_tag" ]; then
        step="tag $tag already exists on origin"
        if $skip_existing; then echo "$step"; exit 0; fi
        exit 1
    fi
    step="cannot check existing releases"
    gh api --paginate 'repos/{owner}/{repo}/releases' --jq '.[].tag_name' > "$tmp/releases"
    step="release $tag already exists"
    if grep -Fxq "$tag" "$tmp/releases"; then
        if $skip_existing; then echo "$step"; exit 0; fi
        exit 1
    fi
fi

if $publish || [ -n "$notes" ]; then
    step="expected a readable, non-empty --notes file"
    [ -f "$notes" ] && [ -r "$notes" ] && grep -q '[^[:space:]]' "$notes" || exit 1
fi

# Older commits predate the toolchain pin and minimum OS plist key.
step="cannot prepare Rust toolchain"
if [ ! -f "$src/rust-toolchain.toml" ]; then
    cp rust-toolchain.toml "$src/"
fi
export MACOSX_DEPLOYMENT_TARGET=12.0
export CARGO_TARGET_DIR="$tmp/target"
app="$CARGO_TARGET_DIR/release/figma-plus.app"
bin="$app/Contents/MacOS/figma-plus"
step="host packaging failed"
(cd "$src" && sh package.sh)
step="unsupported Rust host"
host=$(cd "$src" && rustc -vV)
case "$host" in
    *"host: aarch64-apple-darwin"*) target=x86_64-apple-darwin ;;
    *"host: x86_64-apple-darwin"*) target=aarch64-apple-darwin ;;
    *) exit 1 ;;
esac
step="cannot install Rust target $target"
(cd "$src" && rustup target add "$target")
step="build failed for $target"
(cd "$src" && cargo build --release --locked --target "$target")
step="cannot assemble Universal app"
lipo -create "$CARGO_TARGET_DIR/release/figma-plus" \
    "$CARGO_TARGET_DIR/$target/release/figma-plus" -output "$bin"
plutil -replace LSMinimumSystemVersion -string 12.0 "$app/Contents/Info.plist"
step="app signing or verification failed"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
step="missing Universal architecture"
lipo -info "$bin"
lipo "$bin" -verify_arch x86_64 arm64
for cpu in arm64 x86_64; do
    step="expected macOS 12.0 for $cpu"
    build=$(vtool -arch "$cpu" -show-build "$bin")
    echo "$build"
    echo "$build" | grep -Eq '^[[:space:]]*minos 12\.0(\.0)?[[:space:]]*$'
done

if $smoke; then
    for cpu in arm64 x86_64; do
        step="smoke test failed for $cpu"
        if arch "-$cpu" /usr/bin/true 2>/dev/null; then
            arch "-$cpu" "$bin" --smoke-test
        else
            echo "Warning: cannot run $cpu on this host; skipping smoke test" >&2
        fi
    done
fi

step="cannot create DMG"
dmg="figma-plus-$version-universal.dmg"
mkdir "$tmp/stage" "$mount"
mv "$app" "$tmp/stage/"
ln -s /Applications "$tmp/stage/Applications"
hdiutil create -volname figma-plus -srcfolder "$tmp/stage" -ov -format UDZO "$tmp/$dmg"
step="DMG verification failed"
hdiutil verify "$tmp/$dmg"
step="cannot mount DMG"
hdiutil attach -nobrowse -readonly -mountpoint "$mount" "$tmp/$dmg"
step="invalid signature in DMG"
codesign --verify --strict "$mount/figma-plus.app"
step="DMG app version does not match $version"
plist="$mount/figma-plus.app/Contents/Info.plist"
actual=$(plutil -extract CFBundleShortVersionString raw "$plist")
[ "$actual" = "$version" ]
step="cannot detach DMG"
hdiutil detach "$mount"

dist="$root/target/dist/$tag"
step="cannot write DMG or checksum to $dist"
(cd "$tmp" && shasum -a 256 "$dmg" > SHA256SUMS.txt)
sha256=$(awk 'NR==1 {print $1}' "$tmp/SHA256SUMS.txt")
printf '%s\n' "$sha256" | grep -Eq '^[0-9a-f]{64}$'
mkdir -p "$dist"
mv -f "$tmp/$dmg" "$tmp/SHA256SUMS.txt" "$dist/"
step="cannot write release feed"
base=https://github.com/younghyundev/figma-plus/releases
published=$(date -u +%Y-%m-%dT%H:%M:%SZ)
printf '{"version":"%s","published":"%s","url":"%s","sha256":"%s","dmg":"%s"}\n' \
    "$version" "$published" "$base/tag/$tag" "$sha256" "$base/download/$tag/$dmg" > "$dist/latest.json"
set -- gh release create "$tag" --target "$commit" --title "figma-plus $tag · macOS Universal" \
    --notes-file "${notes:-$root/NOTES.md}" --latest "$dist/$dmg" "$dist/SHA256SUMS.txt" "$dist/latest.json"
print_arg() {
    arg=$1
    case "$arg" in
        *[!A-Za-z0-9_./+-]*) ;;
        *) printf '%s ' "$arg"; return ;;
    esac
    printf "'"
    while [ "${arg%%"'"*}" != "$arg" ]; do
        printf "%s%s" "${arg%%"'"*}" "'\\''"
        arg=${arg#*"'"}
    done
    printf "%s' " "$arg"
}
if $publish; then
    step="cannot publish $tag"
    "$@"
else
    # Keep gh's repository lookup independent of the caller's directory.
    printf '(cd '
    print_arg "$root"
    printf '&& '
    for value do print_arg "$value"; done
    echo ')'
fi

$legacy || exit 0

# Use the same commands for publishing and the copyable dry-run instructions.
gist=dccabcf435a9e483e03e26d148132b39
# Versions through 0.24.0 only accept the old repository URL in latest.json.
url="https://github.com/younghyundev/figma-webview/releases/tag/$tag"
update_feed=$(cat <<'SCRIPT'
set -eu
file=$(mktemp)
trap 'rm -f "$file"' EXIT
published=$(gh release view "$tag" --json publishedAt --jq .publishedAt)
printf '%s\n' "$published" | grep -Eq '^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z$'
printf '{"version":"%s","published":"%s","url":"%s","sha256":"%s"}\n' "$version" "$published" "$url" "$sha256" > "$file"
gh gist edit "$gist" --filename latest.json "$file"
gh gist view "$gist" --raw --filename latest.json | python3 -c '
import json, sys
with open(sys.argv[1]) as expected:
    if json.load(sys.stdin) != json.load(expected):
        sys.exit("latest.json does not match the release")
' "$file"
SCRIPT
)
print_feed_retry() {
    printf "(cd "
    print_arg "$root"
    printf "&& tag='%s' && version='%s' && url='%s' && gist='%s' && sha256='%s' || exit 1\n%s\n)\n" "$tag" "$version" "$url" "$gist" "$sha256" "$update_feed"
}
if $publish; then
    step="$tag is published. Check gh auth status for gist access, then retry the following commands"
    if ! (export tag version url gist sha256; sh -c "$update_feed"); then
        echo "$step" >&2
        print_feed_retry >&2
        step="could not update or verify latest.json. Keep the existing release"
        exit 1
    fi
else
    print_feed_retry
fi
