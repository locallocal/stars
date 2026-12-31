#!/usr/bin/env bash
# Supply a public key obtained independently from the release bundle.
set -euo pipefail
[[ $# = 2 ]] || { printf 'Usage: verify.sh PACKAGE TRUSTED_PUBLIC_KEY.pem\n' >&2; exit 2; }
artifact=$1
key=$2
if [[ $artifact != /* ]]; then artifact="$PWD/$artifact"; fi
[[ -f $artifact && ! -L $artifact && -f $artifact.sig && -f $key ]] ||
    { printf 'Missing package, .sig or trusted public key.\n' >&2; exit 1; }
openssl dgst -sha256 -verify "$key" -signature "$artifact.sig" "$artifact"
