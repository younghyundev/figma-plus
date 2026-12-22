#!/bin/sh
# Sets up update signing on the release Mac. Run it yourself, once:
#   sh tools/setup_update_signer.sh [--reinstall] [<dir>]
# <dir> defaults to ~/.config/figma-plus and receives
#   update-signer            the signing tool, built from tools/update_signer.swift (0700)
#   update-signing-key.se    a Secure Enclave key usable only on this Mac (0600)
#   trusted-update-keys      the public keys release.sh accepts, one X9.63 hex per line
# An existing key or tool is kept; --reinstall rebuilds the tool only. The
# public key printed at the end belongs in src/update_signature.m.
set -eu

reinstall=false
if [ "${1:-}" = --reinstall ]; then
    reinstall=true
    shift
fi
[ "$#" -le 1 ] || { echo "Usage: sh tools/setup_update_signer.sh [--reinstall] [<dir>]" >&2; exit 2; }
dir=${1:-$HOME/.config/figma-plus}
source=$(cd "$(dirname "$0")" && pwd)/update_signer.swift
signer="$dir/update-signer"
key="$dir/update-signing-key.se"
trusted="$dir/trusted-update-keys"

umask 077
mkdir -p "$dir"
chmod 700 "$dir"

if [ ! -x "$signer" ] || $reinstall; then
    work=$(mktemp -d)
    trap 'rm -rf "$work"' EXIT
    xcrun swiftc -O "$source" -o "$work/update-signer"
    chmod 700 "$work/update-signer"
    mv -f "$work/update-signer" "$signer"
    echo "Installed $signer"
else
    echo "Keeping $signer (use --reinstall to rebuild it)"
fi

if [ -e "$key" ]; then
    echo "Keeping the existing key $key"
else
    # Touch ID or the login password is required for every signature.
    "$signer" create --out "$key" >/dev/null
    echo "Created the Secure Enclave key $key"
fi

public=$("$signer" public --key "$key")
printf '%s\n' "$public" | grep -Eqx '04[0-9a-f]{128}'
if [ ! -f "$trusted" ] || ! grep -Fxq "$public" "$trusted"; then
    # Keep keys already trusted, for rotation.
    printf '%s\n' "$public" >> "$trusted"
    chmod 600 "$trusted"
    echo "Added the public key to $trusted"
fi
echo "Public key (add it to src/update_signature.m):"
echo "$public"
