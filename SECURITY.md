# Security Policy

## Supported Versions

Security fixes go into the latest release on
[crates.io](https://crates.io/crates/threatflux-vertex-rust-sdk). Older releases do
not get them.

## Reporting a Vulnerability

**Please do not report security vulnerabilities through public GitHub issues.**

### How to Report

1. **Email**: Send details to [security@threatflux.ai](mailto:security@threatflux.ai)
2. **GitHub Security Advisories**: Use the repository [Security tab](https://github.com/ThreatFlux/vertex_rust_sdk/security/advisories) to report privately

### What to Include

- Type of vulnerability
- Full paths of affected source files
- Location of affected code (tag, branch, commit, or direct URL)
- Step-by-step reproduction instructions
- Proof-of-concept or exploit code if possible
- Impact assessment

### Response Timeline

- **Initial Response**: Within 48 hours
- **Status Update**: Within 5 business days
- **Resolution Target**: Within 90 days

### Safe Harbor

We consider security research conducted in good faith to be authorized. We will not pursue legal action against researchers who:

- Make good faith efforts to avoid privacy violations
- Avoid data destruction or service disruption
- Report vulnerabilities promptly
- Allow reasonable time for remediation before disclosure

## Container Images

Current images hold two static executables (the `vertex` CLI and tini), CA
certificates, an SBOM and account data for a nonroot user. They have no glibc,
zlib, GCC runtime, shell or package manager, so vulnerabilities in those packages
do not apply to them.

Static linking does not remove vulnerabilities from the code that is linked in.
These controls cover it:

- The build links the musl from the Alpine package, not the older copy that comes
  with Rust, and records its version and hash in
  `/usr/share/doc/app/native-build.txt`.
- `cargo audit` and `cargo deny` check the Rust dependencies, and every published
  image is scanned.
- The CA certificates come from a Debian package of at least version
  `20250419+deb13u1`, which removed two distrusted root certificates
  (Debian advisory DSA-6572).
- `make docker-check` rejects an image with a shared library, an unexpected
  executable or one of those two certificates. It also tests sign-in and TLS
  against a local server.
