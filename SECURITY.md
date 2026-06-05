# Security

## Reporting a vulnerability

If you discover a security vulnerability, please report it responsibly:

1. Do **not** open a public issue.
2. Contact the maintainer privately (see the repository owner's profile on
   Codeberg for contact details).
3. Allow reasonable time for a fix before public disclosure.

Reports are acknowledged within 48 hours where possible, and patches are
released promptly.

## Supported versions

Sakka is in its release-candidate phase. Security fixes land on the latest
release — run the most recent tag. Earlier release candidates are not
separately backported.

## Verifying release binaries

Every release binary, the `checksums-sha256.txt` file, and the CycloneDX
SBOM are signed with [minisign](https://jedisct1.github.io/minisign/). Each
signed file has a matching `.minisig` next to it on the
[releases page](https://codeberg.org/0xdev/sakka/releases).

Released binaries:

- `sakka-linux-x86_64` — amd64
- `sakka-linux-aarch64` — arm64

### Signing key

- **Key ID:** `0FF32DCFC66C9C63`
- **Public key:** `RWRjnGzGzy3zD0+ogDWByfownCSGtiPf6iVVBrJaY4wrMMfv0xgCXYgu`

This is the same key checked into the repository as
[`minisign.pub`](minisign.pub). Verifying against the key printed here
avoids trusting a key file fetched from the same place as the binary.

### Verify a binary

```sh
# Install minisign (once)
#   Arch:          pacman -S minisign
#   Fedora:        dnf install minisign
#   Debian/Ubuntu: apt install minisign
#   macOS:         brew install minisign
#   Windows:       scoop install minisign

# Download a release binary and its signature (swap in sakka-linux-aarch64 for arm64)
curl -LO https://codeberg.org/0xdev/sakka/releases/latest/download/sakka-linux-x86_64
curl -LO https://codeberg.org/0xdev/sakka/releases/latest/download/sakka-linux-x86_64.minisig

# Verify against the key published above (no separate key file to trust)
minisign -Vm sakka-linux-x86_64 \
  -P RWRjnGzGzy3zD0+ogDWByfownCSGtiPf6iVVBrJaY4wrMMfv0xgCXYgu
```

A valid signature prints:

```
Signature and comment signature verified
Trusted comment: sakka 1.0.0-rc.8 linux/x86_64
```

The version in the trusted comment reflects the release you downloaded, and
the architecture is `linux/x86_64` or `linux/aarch64`.

### Alternative: verify with the key file

```sh
curl -LO https://codeberg.org/0xdev/sakka/raw/branch/main/minisign.pub
minisign -Vm sakka-linux-x86_64 -p minisign.pub
```

### Checksums and SBOM

`checksums-sha256.txt` lists SHA-256 digests for every release artifact
(both binaries and the SBOM) in one signed file:

```sh
curl -LO https://codeberg.org/0xdev/sakka/releases/latest/download/checksums-sha256.txt
curl -LO https://codeberg.org/0xdev/sakka/releases/latest/download/checksums-sha256.txt.minisig

# Verify the checksums file is authentic...
minisign -Vm checksums-sha256.txt \
  -P RWRjnGzGzy3zD0+ogDWByfownCSGtiPf6iVVBrJaY4wrMMfv0xgCXYgu

# ...then check artifact integrity against it
sha256sum -c checksums-sha256.txt
```

The CycloneDX software bill of materials (`sbom.cdx.json`) is published and
signed (`sbom.cdx.json.minisig`) alongside the binaries for supply-chain
auditing.

## Container image

An amd64 image is published to the Codeberg container registry:

```sh
podman pull codeberg.org/0xdev/sakka:latest
```

The image is assembled in CI from the same `sakka-linux-x86_64` binary that
is signed and attached to the release. The image itself is not separately
signed — trust rests on the registry connection (HTTPS) plus the signed
binary it is built from. There is no published arm64 image; on arm64, run
the verified `sakka-linux-aarch64` binary directly, or build the container
locally from it.
