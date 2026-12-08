# BranchState delivery report

**0.1.0-alpha.1, local development preview.** The complete platform described in the master specification is not finished. No stable release claim.

## Verified on Linux x86-64

- 11 Rust tests passed. They exercised SQLite WAL capture, real CLI isolation, checksum failure, a killed snapshot operation and subsequent recovery, three-way preview, garbage collection, and local API request restrictions.
- Rust format check, Clippy with warnings denied, and optimized Linux build passed.
- Offline TypeScript dashboard build and Node test passed. Headless Chromium verified both a controlled fixture and real Rust-engine state with two independent branches. Five actual engine screenshots are included.
- A **standalone** PostgreSQL 17.12 and Redis 8.0.2 feasibility lab passed on authenticated loopback. It created independent copies and verified restored rows, a PostgreSQL uniqueness constraint and identity state, and Redis string/list values. It is not a registered adapter. The environment did not permit the Unix-socket test.
- Synthetic benchmark on nine visible Linux CPUs, eight samples of each operation, with 32 files (4 MiB) and 10,000 SQLite rows: median approximately 40 ms to snapshot, 43 ms to branch, 36 ms to restore. The compressed deduplicated object store used 4.24 MB for 40.51 MB of referenced snapshot bytes. It excludes the actual branch working copies. These are local sample measurements only.

## Public release and next gates

- Source and Linux preview artifact only. No GitHub repo, GitHub Release, public CI results, registry install, marketplace listing, distribution account changes, or UniqueOSS website deployment are claimed.
- The proposed GitHub URL did not resolve using the available GitHub connection. The environment's GitHub CLI was not signed in and the connector could not create a repository. The version is committed locally for an exact future push.
- Actual PostgreSQL/Redis engine integration and Compose isolation are next. Windows/macOS builds and the full multi-service acceptance suite have not run. No coverage percentage, scalability promise, or full security audit is claimed.
- The alpha has no AI sandbox, remote capabilities, automatic promotion, platform integrations, or stable release. The roadmap shows which phases remain.
