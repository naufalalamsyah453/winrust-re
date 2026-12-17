#!/usr/bin/env bash
# Publish a tested installer, signed with the fork key. Never print the seed.
set -euo pipefail
umask 077
: "${GH_TOKEN:?GitHub release token is missing}"
: "${GH_REPO:?repository is missing}"
: "${WINRUST_SIGNING_KEY:?Set the repository Actions secret WINRUST_SIGNING_KEY before publishing}"
: "${GITHUB_SHA:?source commit is missing}"
test "$GH_REPO" = 'naufalalamsyah453/winrust-re'
version="v$(sed -n 's/^version = "\([0-9]*\.[0-9]*\.[0-9]*\)"$/\1/p' Cargo.toml | head -n1)"
[[ "$version" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]]
test -s dist/plugin-launcher.exe
# Refuse to publish a stale build if another main commit superseded it.
test "$(gh api "repos/$GH_REPO/git/ref/heads/main" --jq .object.sha)" = "$GITHUB_SHA"
# Numeric releases remain immutable except for this explicitly requested, one-time v0.8.12 replacement.
# Permit the exact corrective successor of the failed native-association build; future same-version pushes are refused.
replace=0
if gh release view "$version" >/dev/null 2>&1; then
  previous="$(gh api "repos/$GH_REPO/git/ref/tags/$version" --jq .object.sha)"
  if [[ "$previous" != "$GITHUB_SHA" ]]; then
    if [[ "$version" == v0.8.12 && "$previous" == 3d57b4d7582907bea33eaaa21a502ac2c108b0e4 ]] &&
       [[ "$(gh api "repos/$GH_REPO/commits/$GITHUB_SHA" --jq '.parents[0].sha')" == 25b153d284b7cb7eef898f1d732b8890bb5535cb ]]; then
      replace=1
    else
      echo "Version already released; bump Cargo.toml and Cargo.lock."; exit 1
    fi
  fi
fi
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
# Import the Ed25519 seed into a temporary PKCS#8 DER file.
python3 - "$tmp" <<'PY'
import os, re, pathlib, sys
seed = os.environ["WINRUST_SIGNING_KEY"].strip()
if not re.fullmatch(r"[0-9a-fA-F]{64}", seed):
    raise SystemExit("Signing secret must be exactly 64 hex characters")
pathlib.Path(sys.argv[1], "key.der").write_bytes(bytes.fromhex("302e020100300506032b657004220420" + seed))
PY
unset WINRUST_SIGNING_KEY
actual="$(openssl pkey -inform DER -in "$tmp/key.der" -pubout -outform DER | tail -c 32 | xxd -p -c 32)"
test "$actual" = "$(tr -d '[:space:]' < update-key.pub)" || { echo "Signing key does not match the embedded public key"; exit 1; }
cp dist/plugin-launcher.exe "$tmp/WinRust.exe"
hash="$(sha256sum "$tmp/WinRust.exe" | cut -d' ' -f1)"
printf 'winrust-manifest 1\nversion %s\n%s WinRust.exe\n' "$version" "$hash" > "$tmp/manifest.txt"
openssl pkeyutl -sign -rawin -keyform DER -inkey "$tmp/key.der" -in "$tmp/manifest.txt" -out "$tmp/signature.bin"
xxd -p -c 64 "$tmp/signature.bin" > "$tmp/manifest.sig"
openssl pkey -inform DER -in "$tmp/key.der" -pubout -out "$tmp/public.pem"
openssl pkeyutl -verify -pubin -inkey "$tmp/public.pem" -rawin -in "$tmp/manifest.txt" -sigfile "$tmp/signature.bin"
rm -f "$tmp/key.der"
# Publish the numeric release first: the signed manifest points at this immutable asset.
if ! gh release view "$version" >/dev/null 2>&1; then
  gh release create "$version" "$tmp/WinRust.exe" "$tmp/manifest.txt" "$tmp/manifest.sig" --target "$GITHUB_SHA" --title "WinRust $version" --latest=false --notes "Tested fork build $version. Signed Ed25519 update manifest and SHA-256 verification."
elif [[ "$replace" == 1 ]]; then
  # Update the numeric target before the latest alias. Readers verify hashes/signatures and
  # fail closed if they fetch mixed assets during this short, non-atomic replacement.
  gh release upload "$version" "$tmp/WinRust.exe" "$tmp/manifest.txt" "$tmp/manifest.sig" --clobber
  gh api --method PATCH "repos/$GH_REPO/git/refs/tags/$version" -f sha="$GITHUB_SHA" -F force=true >/dev/null
  gh release edit "$version" --title "WinRust $version" --latest=false --notes "Tested replacement build $version ($GITHUB_SHA). Signed Ed25519 update manifest and SHA-256 verification."
else
  mkdir "$tmp/existing"
  gh release download "$version" -p WinRust.exe -p manifest.txt -p manifest.sig -D "$tmp/existing"
  cmp "$tmp/WinRust.exe" "$tmp/existing/WinRust.exe"
  cmp "$tmp/manifest.txt" "$tmp/existing/manifest.txt"
  cmp "$tmp/manifest.sig" "$tmp/existing/manifest.sig"
fi
# Keep the existing public latest release and download URL; replace assets, then move the alias tag.
cp "$tmp/WinRust.exe" "$tmp/plugin-launcher.exe"
if gh release view latest >/dev/null 2>&1; then
  gh release upload latest "$tmp/plugin-launcher.exe" "$tmp/WinRust.exe" "$tmp/manifest.txt" "$tmp/manifest.sig" --clobber
  gh api --method PATCH "repos/$GH_REPO/git/refs/tags/latest" -f sha="$GITHUB_SHA" -F force=true >/dev/null
  gh release edit latest --title "WinRust Latest ($version)" --latest --notes "Signed fork build $version ($GITHUB_SHA). Stable download: plugin-launcher.exe. Existing upstream-channel installations must run this installer once to migrate."
else
  gh release create latest "$tmp/plugin-launcher.exe" "$tmp/WinRust.exe" "$tmp/manifest.txt" "$tmp/manifest.sig" --target "$GITHUB_SHA" --title "WinRust Latest ($version)" --latest --notes "Signed fork build $version ($GITHUB_SHA)."
fi
echo "Published $version as latest."
