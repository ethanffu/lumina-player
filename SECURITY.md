# Security Policy

## Supported versions

Lumina Player is under active development. Security fixes are applied to the latest code on the
`main` branch.

## Reporting a vulnerability

Please do **not** report security vulnerabilities in public issues, discussions or pull requests.

Report vulnerabilities privately through GitHub's private vulnerability reporting:

1. Go to https://github.com/ethanffu/lumina-player/security/advisories/new
2. Describe the vulnerability, affected version or commit, and reproduction steps or proof of
   concept.
3. Include the potential impact and any suggested mitigation if known.

You can expect an acknowledgement and follow-up in the private advisory thread. Please allow time
for a fix to be developed and released before publicly disclosing the issue.

## Scope

Security reports are especially welcome for:

- Memory-safety issues in Rust or FFI code, including the libmpv bindings and EGL renderer
- Path traversal, unsafe file writes, or overwritten user files
- Credential leakage (for example network headers, proxy URLs or API keys in logs or config)
- Subtitle, lyrics, danmaku, CUE or playlist parsing vulnerabilities
- IPC socket permission or spoofing issues
- Packaging and AppImage supply-chain or library-bundling issues

Out-of-scope reports include vulnerabilities in upstream dependencies that have not been adapted
to Lumina Player; please report those to the respective upstream projects as well.
