# Release checklist

- [ ] Verify cross-platform CI on the exact commit and test installation in clean environments.
- [ ] Produce per-platform SHA-256 sums and attach verified artifacts to a draft prerelease.
- [ ] Review the planned public publisher/namespace before pushing; don't reuse an unrelated repository.
- [ ] Measure a realistic multi-resource baseline, then publish documented hardware and datasets with p50/p95 results.
- [ ] Verify core PostgreSQL, Redis and Compose against the acceptance spec before any stable tag.
- [ ] Verify registry installs before listing packages on uniqueoss.com.
- [ ] Review recovery and failure behavior beyond process interruption (disk pressure, filesystem crash, metadata corruption).
