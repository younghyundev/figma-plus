# Helpers for release.sh, kept separate so tests can source them with a gh
# stand-in. POSIX sh; callers run with set -eu. Functions return nonzero on
# any failure and never print key material. Function-local names start with
# an underscore because POSIX sh has no local variables.

# Absolute paths: the build puts ~/.cargo/bin first in PATH. Tests may point
# release_openssl at another OpenSSL build.
ossl() { "${release_openssl:-/usr/bin/openssl}" "$@"; }
hex() { /usr/bin/xxd "$@"; }

# The fixed DER prefix of a P-256 SubjectPublicKeyInfo. Appending a 65-byte
# X9.63 point (04 || X || Y) gives the full public key.
update_key_header=3059301306072a8648ce3d020106082a8648ce3d030107034200

# Prints the app's update keys (X9.63 hex) listed in src/update_signature.m.
update_keys() {
    [ -r "$1" ] || return 1
    sed -n 's/^[[:space:]]*@"\(04[0-9a-f]\{128\}\)",[[:space:]]*$/\1/p' "$1"
}

# Prints the keys in a trusted key list: one X9.63 hex key per line, the file
# tools/setup_update_signer.sh writes outside the repository.
trusted_keys() {
    [ -r "$1" ] || return 1
    grep -Ex '04[0-9a-f]{128}' "$1"
}

# same_keys <keys> <keys>: succeeds when both newline-separated lists hold
# the same non-empty set of keys.
same_keys() {
    _a=$(printf '%s\n' "$1" | sed '/^$/d' | sort -u)
    _b=$(printf '%s\n' "$2" | sed '/^$/d' | sort -u)
    [ -n "$_a" ] && [ "$_a" = "$_b" ]
}

# The exact bytes the app verifies (fp_release_message in update_signature.m):
# version, DMG checksum, DMG URL and release page.
update_message() {
    printf 'figma-plus-update-v2\n%s\n%s\n%s\n%s\n' "$1" "$2" "$3" "$4"
}

# sign_update <signer> <key file> <version> <sha256> <dmg url> <page url> <work dir>
# Prints the base64 DER signature from the Secure Enclave signer, which asks
# for Touch ID and shows the version and checksum it signs.
sign_update() {
    update_message "$3" "$4" "$5" "$6" > "$7/update.msg" &&
        "$1" sign --key "$2" --message "$7/update.msg"
}

# verify_update <version> <sha256> <dmg url> <page url> <base64 signature> <trusted key list> <work dir>
# Succeeds when one of the trusted keys verifies the signature.
verify_update() {
    update_message "$1" "$2" "$3" "$4" > "$7/verify.msg" || return 1
    printf '%s' "$5" | ossl base64 -d -A > "$7/verify.sig" || return 1
    for _key in $(trusted_keys "$6"); do
        printf '%s%s' "$update_key_header" "$_key" | hex -r -p > "$7/verify.der" || return 1
        ossl pkey -pubin -inform DER -in "$7/verify.der" -out "$7/verify.pem" 2>/dev/null || continue
        if ossl dgst -sha256 -verify "$7/verify.pem" -signature "$7/verify.sig" "$7/verify.msg" >/dev/null 2>&1; then
            return 0
        fi
    done
    return 1
}

# Compares dotted versions: succeeds when $1 < $2.
version_lt() {
    [ "$1" != "$2" ] &&
        [ "$(printf '%s\n%s\n' "$1" "$2" | sort -t. -k1,1n -k2,2n -k3,3n | head -n 1)" = "$1" ]
}

# Prints the newest X.Y.Z among published, non-prerelease releases.
newest_published() {
    _tags=$(gh api --paginate 'repos/{owner}/{repo}/releases' \
        --jq '.[] | select((.draft | not) and (.prerelease | not)) | .tag_name') || return 1
    printf '%s\n' "$_tags" | sed -n 's/^v\([0-9][0-9]*\.[0-9][0-9]*\.[0-9][0-9]*\)$/\1/p' |
        sort -t. -k1,1n -k2,2n -k3,3n | tail -n 1
}

# release_complete <tag> <version>: 0 when the published release (not a draft
# or prerelease) has the DMG, SHA256SUMS.txt and latest.json, 1 when not, 2 on
# an API error.
release_complete() {
    _names=$(gh api --paginate 'repos/{owner}/{repo}/releases' --jq \
        ".[] | select((.draft | not) and (.prerelease | not) and .tag_name == \"$1\") | .assets[] | select(.state == \"uploaded\") | .name") ||
        return 2
    for _name in "figma-plus-$2-universal.dmg" SHA256SUMS.txt latest.json; do
        printf '%s\n' "$_names" | grep -Fxq "$_name" || return 1
    done
}

# Prints the ids of releases for <tag> that are not drafts, prereleases included.
public_ids() {
    gh api --paginate 'repos/{owner}/{repo}/releases' --jq ".[] | select((.draft | not) and .tag_name == \"$1\") | .id"
}

# Prints the ids of draft releases for <tag>.
draft_ids() {
    gh api --paginate 'repos/{owner}/{repo}/releases' --jq ".[] | select(.draft and .tag_name == \"$1\") | .id"
}

# discard_draft <release id>: deletes it only if GitHub still reports it as a
# draft. Anything uncertain keeps the release and fails.
discard_draft() {
    case "$1" in ''|*[!0-9]*) return 1 ;; esac
    _state=$(gh api "repos/{owner}/{repo}/releases/$1" --jq '.draft') || return 1
    [ "$_state" = true ] || return 1
    gh api -X DELETE "repos/{owner}/{repo}/releases/$1" >/dev/null || return 1
    echo "Deleted draft release $1" >&2
}

# asset_bytes <asset id> <file>: downloads a release asset, drafts included.
asset_bytes() {
    gh api -H 'Accept: application/octet-stream' "repos/{owner}/{repo}/releases/assets/$1" > "$2"
}

# upload_asset <upload url> <file>: uploads to that release by id, never by tag.
# The URL is the upload_url GitHub returned for the draft, without its template.
upload_asset() {
    case "$1" in https://uploads.github.com/repos/*/releases/*/assets) ;; *) return 1 ;; esac
    _uploaded=$(gh api -X POST "$1?name=$(basename "$2")" -H 'Content-Type: application/octet-stream' \
        --input "$2" --jq '.state') || return 1
    [ "$_uploaded" = uploaded ]
}

# check_draft <draft id> <dist dir> <work dir> <signed sha256> <file>...
# Succeeds when the draft holds exactly these files with the same sizes, the
# DMG GitHub serves has the signed checksum, and small files have the same bytes.
check_draft() {
    _draft=$1 _dist=$2 _work=$3 _sha=$4
    shift 4
    gh api "repos/{owner}/{repo}/releases/$_draft" \
        --jq '.assets[] | [.name, (.size | tostring), .state, (.id | tostring)] | @tsv' > "$_work/assets" || return 1
    [ "$(wc -l < "$_work/assets" | tr -d ' ')" -eq "$#" ] || return 1
    for _file do
        _size=$(stat -f %z "$_dist/$_file") || return 1
        awk -F '\t' -v n="$_file" -v s="$_size" '$1 == n && $2 == s && $3 == "uploaded" { found = 1 } END { exit !found }' \
            "$_work/assets" || return 1
        _id=$(awk -F '\t' -v n="$_file" '$1 == n { print $4 }' "$_work/assets")
        asset_bytes "$_id" "$_work/remote-$_file" || return 1
        case "$_file" in
            *.dmg)
                _got=$(/usr/bin/shasum -a 256 "$_work/remote-$_file" | awk '{ print $1 }')
                rm -f "$_work/remote-$_file"
                [ "$_got" = "$_sha" ] || return 1 ;;
            *) cmp -s "$_work/remote-$_file" "$_dist/$_file" || return 1 ;;
        esac
    done
}

# verify_published <tag> <version> <trusted key list> <work dir>
# Checks a published release before reusing its checksum: its latest.json must
# name this version, its tag page and DMG, carry a signature from a trusted
# key, and the DMG GitHub serves must have that checksum, as SHA256SUMS.txt
# says too. Prints the checksum.
verify_published() {
    _dmg="figma-plus-$2-universal.dmg"
    _base=https://github.com/younghyundev/figma-plus/releases
    gh api "repos/{owner}/{repo}/releases/tags/$1" \
        --jq '.assets[] | select(.state == "uploaded") | [.name, (.id | tostring)] | @tsv' > "$4/published" || return 1
    for _name in latest.json SHA256SUMS.txt "$_dmg"; do
        _id=$(awk -F '\t' -v n="$_name" '$1 == n { print $2 }' "$4/published")
        case "$_id" in ''|*[!0-9]*) return 1 ;; esac
        asset_bytes "$_id" "$4/published-$_name" || return 1
    done
    _feed="$4/published-latest.json"
    _field() { /usr/bin/plutil -extract "$1" raw -o - "$_feed" 2>/dev/null; }
    [ "$(_field version)" = "$2" ] && [ "$(_field url)" = "$_base/tag/$1" ] &&
        [ "$(_field dmg)" = "$_base/download/$1/$_dmg" ] || return 1
    _sha=$(_field sha256) && _signature=$(_field signature) || return 1
    printf '%s\n' "$_sha" | grep -Eqx '[0-9a-f]{64}' || return 1
    verify_update "$2" "$_sha" "$_base/download/$1/$_dmg" "$_base/tag/$1" "$_signature" "$3" "$4" || return 1
    [ "$(/usr/bin/shasum -a 256 "$4/published-$_dmg" | awk '{ print $1 }')" = "$_sha" ] || return 1
    rm -f "$4/published-$_dmg"
    awk -v n="$_dmg" -v h="$_sha" '$2 == n && $1 == h { found = 1 } END { exit !found }' "$4/published-SHA256SUMS.txt" ||
        return 1
    printf '%s\n' "$_sha"
}
