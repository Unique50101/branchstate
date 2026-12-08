# Stable release checklist

The repository is public development source, not a release. Do not publish preview tags, releases, or packages while these gates are incomplete.

- [ ] Verify cross-platform CI on the exact candidate commit and test installation in clean environments. A source matrix pass is not an installer pass.
- [ ] Run version-matched PostgreSQL, Redis and Valkey acceptance checks, then verify Compose and application health against the full [historical acceptance specification](spec-audit.md).
- [ ] Review hazards and failure recovery beyond process interruption: disk pressure, filesystem crashes, metadata corruption and credential isolation.
- [ ] Record meaningful multi-resource measurements with the hardware, datasets, and p50/p95 latency. Label single-run measurements and avoid extrapolation.
- [ ] Verify publisher rights, exact namespaces, signing and clean installation of the proposed stable artifacts. Produce SHA-256 sums for each platform.
- [ ] Publish only after the verified stable gates pass. Confirm the platform listings and update the existing UniqueOSS directory only for installs actually verified.
