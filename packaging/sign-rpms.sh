#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Signs .rpm files in place and checks the signatures.
#
# Usage: sign-rpms.sh FILE.rpm...
# Environment:
#   SIGNING_KEY      the fingerprint of the signing key, in the gpg keyring ($GNUPGHOME)
#   PASSPHRASE_FILE  optional: a file holding the key's passphrase
# Needs rpmsign and rpmkeys (the rpm package) and gpg.
set -euo pipefail
: "${SIGNING_KEY:?Set SIGNING_KEY to the fingerprint of the signing key.}"

extra="--batch --pinentry-mode loopback"
if [[ -n "${PASSPHRASE_FILE:-}" ]]; then
    extra+=" --passphrase-file $PASSPHRASE_FILE"
fi
rpmsign --addsign \
    --define "_gpg_name $SIGNING_KEY" \
    --define "_gpg_sign_cmd_extra_args $extra" \
    "$@"

# Verify against a throwaway rpm database that only knows this key.
db=$(mktemp -d)
key=$(mktemp)
trap 'rm -rf "$db" "$key"' EXIT
gpg --armor --export "$SIGNING_KEY" > "$key"
rpmkeys --dbpath "$db" --import "$key"
for file in "$@"; do
    result=$(rpmkeys --dbpath "$db" --checksig "$file")
    echo "$result"
    if [[ "$result" != *"signatures OK"* ]]; then
        echo "$file is not signed." >&2
        exit 1
    fi
done
