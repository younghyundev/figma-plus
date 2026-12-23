#!/bin/sh
# Builds and runs the standalone Objective-C tests that need no screen.
# test_strip.m is left out: it opens a window and posts mouse events, which
# hosted runners do not handle reliably (see the smoke test note in ci.yml).
# test_whats_new.m runs without --screen here for the same reason; stand-in
# windows cover when it appears, and --screen opens the real window.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
cd "$root"

cc() {
    name=$1
    shift
    clang -fobjc-arc -Wall -Werror "$@" -o "$out/$name"
}

rustc --edition 2021 --crate-type staticlib -O tools/quit_fixture.rs -o "$out/libquit_fixture.a"
rustc --edition 2021 --crate-type staticlib -O tools/whats_new_fixture.rs -o "$out/libwhats_new_fixture.a"
cc test-self-update -framework AppKit -framework Security tools/test_self_update.m
cc test-update-ui -framework AppKit -framework Security -framework UniformTypeIdentifiers tools/test_update_ui.m
cc test-update-quit -framework AppKit -framework Security tools/test_update_quit.m "$out/libquit_fixture.a"
cc test-titled-link -framework AppKit -framework WebKit tools/test_titled_link.m
cc test-whats-new -framework AppKit tools/test_whats_new.m "$out/libwhats_new_fixture.a"
cc test-alert-keys -framework AppKit -framework WebKit tools/test_alert_keys.m

for test in test-self-update test-update-ui test-update-quit test-titled-link test-whats-new test-alert-keys; do
    echo "== $test"
    (cd "$out" && "./$test")
done

# The release signer: sign with a throwaway Secure Enclave key that needs no
# Touch ID, then check the signature with the app's own code. Macs without a
# Secure Enclave, such as hosted CI runners, only build it.
echo "== update-signer"
xcrun swiftc -O tools/update_signer.swift -o "$out/update-signer"
if "$out/update-signer" create --out "$out/test.se" --without-user-presence > "$out/test.hex" 2> "$out/signer.err"; then
    base=https://github.com/younghyundev/figma-plus/releases
    hash=$(printf '%064d' 0 | tr 0 c)
    printf 'figma-plus-update-v2\n1.2.3\n%s\n%s\n%s\n' "$hash" "$base/download/v1.2.3/figma-plus-1.2.3-universal.dmg" \
        "$base/tag/v1.2.3" > "$out/message"
    signature=$("$out/update-signer" sign --key "$out/test.se" --message "$out/message")
    printf '{"version":"1.2.3","url":"%s","sha256":"%s","dmg":"%s","signature":"%s"}\n' "$base/tag/v1.2.3" "$hash" \
        "$base/download/v1.2.3/figma-plus-1.2.3-universal.dmg" "$signature" > "$out/latest.json"
    "$out/test-self-update" verify "$out/latest.json" "$(cat "$out/test.hex")"
    # An existing key is never replaced, and only update messages are signed.
    if "$out/update-signer" create --out "$out/test.se" --without-user-presence 2>/dev/null; then exit 1; fi
    printf 'not an update message\n' > "$out/bad"
    if "$out/update-signer" sign --key "$out/test.se" --message "$out/bad" 2>/dev/null; then exit 1; fi
    echo "OK"
elif grep -q "no Secure Enclave" "$out/signer.err"; then
    echo "Skipped: no Secure Enclave on this Mac"
else
    cat "$out/signer.err" >&2
    exit 1
fi
echo "All Objective-C tests passed"
