# Security

## Verifying Release Binaries

Every Sakka release binary is signed with [minisign](https://jedisct1.github.io/minisign/).
Each binary and the checksums file have a corresponding `.minisig` signature.

### Quick verification

```sh
# Install minisign (once)
# Arch: pacman -S minisign
# macOS: brew install minisign
# Debian/Ubuntu: apt install minisign

# Download the binary + signature + public key
curl -LO https://codeberg.org/lechuck/sakka/releases/latest/download/sakka-linux-x86_64
curl -LO https://codeberg.org/lechuck/sakka/releases/latest/download/sakka-linux-x86_64.minisig
curl -LO https://codeberg.org/lechuck/sakka/raw/branch/main/minisign.pub

# Verify
minisign -Vm sakka-linux-x86_64 -p minisign.pub
```

If the signature is valid, you'll see:

```
Signature and comment signature verified
Trusted comment: sakka v0.69.0 linux/x86_64
```

### Verifying checksums

```sh
curl -LO https://codeberg.org/lechuck/sakka/releases/latest/download/checksums-sha256.txt
curl -LO https://codeberg.org/lechuck/sakka/releases/latest/download/checksums-sha256.txt.minisig

# Verify the checksums file signature
minisign -Vm checksums-sha256.txt -p minisign.pub

# Then verify binary integrity
sha256sum -c checksums-sha256.txt
```

## Reporting Vulnerabilities

If you discover a security vulnerability, please report it responsibly:

1. Do **not** open a public issue.
2. Email the maintainer directly (see the repository owner's profile for contact info).
3. Allow reasonable time for a fix before public disclosure.

We aim to acknowledge reports within 48 hours and release patches promptly.
