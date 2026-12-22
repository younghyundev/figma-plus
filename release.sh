#!/bin/sh
set -eu

usage() {
    cat >&2 <<'USAGE'
Usage: sh release.sh [--commit <rev>] [--skip-smoke] [--notes <file>] [--publish [--skip-existing]] [--legacy-feed]
       sh release.sh --tag <vX.Y.Z> --legacy-feed [--publish]
Releases are signed and published only on the maintainer's Mac, with the
Secure Enclave key that tools/setup_update_signer.sh created. Each signature
asks for Touch ID. A dry run builds an unsigned latest.json. --tag updates the
legacy Gist feed from an already published release without building.
FP_UPDATE_SIGNER, FP_UPDATE_KEY, FP_UPDATE_TRUSTED and FP_RELEASE_LOCK
override the default paths (tests only).
USAGE
    exit 2
}

if [ -n "${UPDATE_SIGNING_KEY:-}${UPDATE_SIGNING_KEY_FILE:-}" ]; then
    echo "UPDATE_SIGNING_KEY and UPDATE_SIGNING_KEY_FILE are not used any more; see tools/setup_update_signer.sh." >&2
    exit 2
fi
# Outside the repository, so a checkout cannot change them.
config="$HOME/.config/figma-plus"
signer=${FP_UPDATE_SIGNER:-$config/update-signer}
signing_key=${FP_UPDATE_KEY:-$config/update-signing-key.se}
trusted=${FP_UPDATE_TRUSTED:-$config/trusted-update-keys}
lock_path=${FP_RELEASE_LOCK:-$HOME/Library/Caches/figma-plus/release.lock}
unset FP_UPDATE_SIGNER FP_UPDATE_KEY FP_UPDATE_TRUSTED FP_RELEASE_LOCK

rev=HEAD
rev_given=false
smoke=true
publish=false
legacy=false
skip_existing=false
notes=
release_tag=
while [ "$#" -gt 0 ]; do
    case "$1" in
        --commit|--notes|--tag)
            case "${2:-}" in ''|--*) usage ;; esac
            case "$1" in
                --commit) rev=$2; rev_given=true ;;
                --notes) notes=$2 ;;
                *) release_tag=$2 ;;
            esac
            shift ;;
        --skip-smoke) smoke=false ;;
        --legacy-feed) legacy=true ;;
        --skip-existing) skip_existing=true ;;
        --publish) publish=true ;;
        *) usage ;;
    esac
    shift
done

if $skip_existing && ! $publish; then usage; fi
# Whoever can push to main controls what CI builds, so CI never signs.
if [ "${GITHUB_ACTIONS:-}" = true ] && $publish; then
    echo "Signing and publishing run only on the release Mac, not in GitHub Actions." >&2
    exit 2
fi
if [ -n "$release_tag" ]; then
    # Only the Gist update runs for an existing release.
    if ! $legacy || $rev_given || [ -n "$notes" ] || $skip_existing || ! $smoke; then usage; fi
    printf '%s\n' "$release_tag" | grep -Eq '^v[0-9]+\.[0-9]+\.[0-9]+$' || usage
fi

case "$notes" in
    ''|/*) ;;
    *) notes="$PWD/$notes" ;;
esac
root=$(git rev-parse --show-toplevel)
cd "$root"
. "$root/tools/release_lib.sh"

step="create temporary directory"
tmp=
mount=
tag=
draft=
lock=
cleanup() {
    status=$?
    trap - EXIT HUP INT TERM
    if [ "$status" -ne 0 ]; then
        echo "Release failed: $step (exit $status)" >&2
    fi
    # Remove only the draft this run created, and only while it is a draft.
    if [ -n "$draft" ] && ! discard_draft "$draft"; then
        echo "Kept release $draft for $tag: it is not a draft or its state is unknown. Check it on GitHub." >&2
    fi
    if [ -n "$lock" ] && [ "$(readlink "$lock" 2>/dev/null || true)" = "$$" ]; then rm -f "$lock"; fi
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

# One publishing run at a time on this Mac, across clones. The lock is a
# symbolic link whose target is the owner's pid, created atomically, so it is
# never present without its owner.
if $publish; then
    step="cannot create the release lock $lock_path"
    mkdir -p "$(dirname "$lock_path")"
    if ! ln -s "$$" "$lock_path" 2>/dev/null; then
        owner=$(readlink "$lock_path" 2>/dev/null || true)
        step="another release.sh --publish (pid $owner) holds $lock_path"
        if [ -n "$owner" ] && kill -0 "$owner" 2>/dev/null; then exit 1; fi
        # A dead owner's lock: remove it only if it still names that owner.
        [ "$(readlink "$lock_path" 2>/dev/null || true)" = "$owner" ] && rm -f "$lock_path"
        ln -s "$$" "$lock_path"
    fi
    lock=$lock_path
fi

# Gist feed for 0.24.0 and earlier, which only read the Gist and only accept
# the old repository URL. Its format must not change.
gist=dccabcf435a9e483e03e26d148132b39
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
legacy_feed() {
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
        echo "Updated the legacy feed to $tag"
    else
        print_feed_retry
    fi
}

# The Gist always names the newest release. Its checksum comes from the
# published latest.json once a trusted key verifies it and the DMG GitHub
# serves matches it. The newest release is read again right before the Gist
# changes. With "skip", a release that is no longer the newest leaves the
# Gist alone.
legacy_from_release() {
    step="cannot read published releases"
    newest=$(newest_published)
    if [ "$newest" != "$version" ] && [ "${1:-}" = skip ]; then
        echo "Not updating the legacy feed: v$newest is newer than $tag" >&2
        return 0
    fi
    step="$tag is not the newest published release (v$newest); the legacy feed would move users back"
    [ "$newest" = "$version" ]
    step="the published $tag does not verify: latest.json must carry a signature from $trusted and the DMG must match it"
    sha256=$(verify_published "$tag" "$version" "$trusted" "$tmp")
    legacy_feed
}

if [ -n "$release_tag" ]; then
    tag=$release_tag
    version=${tag#v}
    step="cannot check $tag"
    state=0
    release_complete "$tag" "$version" || state=$?
    step="$tag is not a complete published release"
    [ "$state" -eq 0 ]
    legacy_from_release
    exit 0
fi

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
dmg="figma-plus-$version-universal.dmg"
echo "Preparing figma-plus $tag from $commit"

if $publish; then
    step="$commit is not on origin/main"
    git merge-base --is-ancestor "$commit" refs/remotes/origin/main
    step="cannot check remote tag $tag"
    remote_tag=$(git ls-remote --tags origin "refs/tags/$tag")
    step="cannot check existing releases"
    state=0
    release_complete "$tag" "$version" || state=$?
    [ "$state" -ne 2 ]
    if [ "$state" -eq 0 ]; then
        step="release $tag is already published"
        if ! $skip_existing; then exit 1; fi
        echo "$step"
        # Same result as the run that published it.
        if $legacy; then legacy_from_release skip; fi
        exit 0
    fi
    # An incomplete or prerelease release, even without its tag, needs a person.
    step="cannot list releases for $tag"
    public=$(public_ids "$tag")
    step="release $(printf '%s' "$public" | tr '\n' ' ')for $tag is published without all files or as a prerelease; fix it on GitHub"
    [ -z "$public" ]
    if [ -n "$remote_tag" ]; then
        # A tag without a complete release needs a person to decide.
        step="tag $tag exists without a complete published release; fix or delete it manually"
        exit 1
    fi
    # Never delete a draft this run did not create.
    step="cannot list draft releases for $tag"
    others=$(draft_ids "$tag")
    step="draft releases for $tag already exist ($(printf '%s' "$others" | tr '\n' ' ')); check and delete them on GitHub, then retry"
    [ -z "$others" ]
fi

if $publish || [ -n "$notes" ]; then
    step="expected a readable, non-empty --notes file"
    [ -f "$notes" ] && [ -r "$notes" ] && grep -q '[^[:space:]]' "$notes" || exit 1
fi

if $publish; then
    # Check before the long build. The keys the app at $commit trusts must be
    # exactly the keys recorded on this Mac, so a commit cannot add its own.
    step="publishing needs $signer, $signing_key and $trusted; run tools/setup_update_signer.sh"
    [ -x "$signer" ] && [ -r "$signing_key" ] && [ -r "$trusted" ] || exit 1
    step="src/update_signature.m at $commit does not list exactly the keys in $trusted"
    same_keys "$(update_keys "$src/src/update_signature.m" || true)" "$(trusted_keys "$trusted" || true)"
    step="the Secure Enclave key $signing_key is not in $trusted"
    public_key=$("$signer" public --key "$signing_key")
    trusted_keys "$trusted" | grep -Fxq "$public_key"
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
# The Universal app keeps the host bundle's resources, including What's New.
# Commits whose package.sh predates What's New bundle no notes.
if grep -q 'Resources/release-notes-' "$src/package.sh"; then
    step="release-notes/$version.md is not in the app"
    if [ -f "$src/release-notes/$version.md" ]; then
        cmp -s "$src/release-notes/$version.md" "$app/Contents/Resources/release-notes-$version.md"
    else
        echo "Warning: release-notes/$version.md is missing at $commit; the app will have no What's New" >&2
    fi
fi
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
dmg_url="$base/download/$tag/$dmg"
page_url="$base/tag/$tag"
published=$(date -u +%Y-%m-%dT%H:%M:%SZ)
if $publish; then
    # Show what is about to be signed. Touch ID follows.
    step="cannot read published releases"
    previous=$(newest_published)
    echo
    if [ -n "$previous" ] && git fetch -q --no-tags origin "refs/tags/v$previous" 2>/dev/null; then
        echo "Commits since v$previous:"
        git log --oneline "FETCH_HEAD..$commit"
    else
        echo "No earlier release to compare with. Latest commits:"
        git log --oneline -20 "$commit"
    fi
    echo "Signing figma-plus $version"
    echo "DMG SHA-256: $sha256"
    step="cannot sign latest.json: Touch ID was canceled, this Mac is locked, or the signer failed"
    signature=$(sign_update "$signer" "$signing_key" "$version" "$sha256" "$dmg_url" "$page_url" "$tmp")
    step="latest.json signature does not verify with the keys in $trusted"
    verify_update "$version" "$sha256" "$dmg_url" "$page_url" "$signature" "$trusted" "$tmp"
    printf '{"version":"%s","published":"%s","url":"%s","sha256":"%s","dmg":"%s","signature":"%s"}\n' \
        "$version" "$published" "$page_url" "$sha256" "$dmg_url" "$signature" > "$dist/latest.json"
    echo "Signed latest.json"
else
    # Apps install only signed releases, so this build is for checking only.
    printf '{"version":"%s","published":"%s","url":"%s","sha256":"%s","dmg":"%s"}\n' \
        "$version" "$published" "$page_url" "$sha256" "$dmg_url" > "$dist/latest.json"
    echo "Dry run: latest.json is unsigned and must not be published"
fi

if ! $publish; then
    echo "Dry run: $dist has $dmg, SHA256SUMS.txt and latest.json"
    echo "Publish on the release Mac: sh release.sh --commit $commit --notes <file> --publish"
    if $legacy; then
        # Only a published, verified release may feed the Gist.
        echo "After publishing, update the legacy feed: sh release.sh --tag $tag --legacy-feed --publish"
    fi
    exit 0
fi

# Upload to a draft, check what GitHub stored, then publish in one step so
# the feed never points at a missing or partial DMG.
step="cannot create draft release $tag"
created=$(gh api -X POST 'repos/{owner}/{repo}/releases' -f tag_name="$tag" -f target_commitish="$commit" \
    -f name="figma-plus $tag · macOS Universal" -F body=@"$notes" -F draft=true --jq '[.id, .upload_url] | @tsv')
step="GitHub returned an unexpected draft release; check the drafts for $tag"
created_id=$(printf '%s\n' "$created" | awk -F '\t' 'NR == 1 { print $1 } END { if (NR != 1) exit 1 }')
case "$created_id" in
    ''|*[!0-9]*) exit 1 ;;
esac
draft=$created_id
upload_url=$(printf '%s\n' "$created" | awk -F '\t' '{ print $2 }')
upload_url=${upload_url%%\{*}
# Upload to this draft by its id, never by tag.
for file in "$dmg" SHA256SUMS.txt latest.json; do
    step="cannot upload $file to draft release $draft"
    upload_asset "$upload_url" "$dist/$file"
done
step="draft release $tag does not match the signed files"
check_draft "$draft" "$dist" "$tmp" "$sha256" "$dmg" SHA256SUMS.txt latest.json

# A release published late, after a newer one, must not become "latest":
# releases/latest/download/latest.json is the feed every app reads. Decide
# right before publishing.
step="cannot read published releases"
newest=$(newest_published)
make_latest=true
if [ -n "$newest" ] && version_lt "$version" "$newest"; then
    make_latest=false
    echo "Warning: v$newest is newer, so $tag is published without becoming the latest release" >&2
fi
# Once the publish request is sent the release is never deleted
# automatically: its outcome may be unknown.
published_id=$draft
draft=
step="the request to publish release $published_id ($tag) failed or its result is unknown; check it on GitHub before retrying"
gh api -X PATCH "repos/{owner}/{repo}/releases/$published_id" -F draft=false -f make_latest="$make_latest" >/dev/null
step="$tag was published but is not complete; check the release page"
for attempt in 1 2 3; do
    state=0
    release_complete "$tag" "$version" || state=$?
    if [ "$state" -eq 0 ] || [ "$attempt" -eq 3 ]; then break; fi
    sleep 5
done
[ "$state" -eq 0 ]
echo "Published $tag (latest: $make_latest)"

$legacy || exit 0
legacy_from_release skip
