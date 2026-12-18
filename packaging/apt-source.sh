#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-only
# Prints the apt source file for the CosmicMail repository, with the public key written into
# Signed-By so that no separate keyring file is needed.
# Usage: apt-source.sh KEY.asc [URI]
set -eu

key=$1
uri=${2:-https://packages.cosmicmail.app/deb}

printf 'Types: deb\nURIs: %s\nSuites: stable\nComponents: main\nArchitectures: amd64 arm64\nSigned-By:\n' "$uri"
# deb822 continuation lines start with a space, and an empty line is written as " .".
sed -e 's/^$/./' -e 's/^/ /' "$key"
