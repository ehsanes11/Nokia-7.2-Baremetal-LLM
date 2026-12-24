# Security policy

Security is a project requirement, not a later enhancement.

## Device safety

- Reconnaissance commands must be read-only.
- No partition writes, unlock operations, erase, format, or slot changes are permitted as routine project steps.
- Never assume a boot image is compatible because the SoC name matches.
- A RAM-only boot still carries risk; require exact-device review and a recovery plan.

## Secrets and sensitive data

Never commit:
- IMEI, serial number, unlock credentials/tokens, private keys, passwords, API tokens;
- personal account data or unredacted diagnostic dumps;
- proprietary firmware or binary images without redistribution permission.

Use local untracked files for sensitive diagnostics and redact before sharing.

## Supply chain

- Prefer official upstream source repositories and pinned commits.
- Verify downloaded source and model checksums where available.
- Do not pipe unreviewed remote scripts directly into a root shell.
- Keep third-party licenses and provenance documented.

## Reporting

Do not publish exploitable device vulnerabilities or private identifiers in issues. Coordinate sensitive reports privately with maintainers/vendors.
