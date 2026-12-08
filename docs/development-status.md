# Development status: v0.1.0-alpha.1

| Area | Status |
|---|---|
| Rust CLI, strict JSON/YAML config, discovery hints, resource order | Implemented |
| Local SQLite metadata, job history, advisory process lock | Implemented |
| SHA-256/zstd object store and incremental artifact deduplication | Implemented; full SQLite logical state is captured, not incremental pages |
| Local-files and SQLite snapshot and new-branch restore | Implemented |
| Artifact diff and three-way conflict preview | Implemented; no database row diff or automatically applied merge |
| Snapshot deletion and immutable-object garbage collection | Implemented; no destructive branch working-directory cleanup |
| Crash recovery | Abort and retry supported; resumable operation phases and stale stage pruning are not implemented |
| Dashboard and local API | Read-only status, branches, timeline, journal and storage |
| PostgreSQL, Redis, Compose | Not integrated. The services lab is separate from the engine |
| Other adapters, migration harness, portability, crypto, agent orchestration, SDKs, MCP, marketplace packages | Not implemented |
| CI, hosting and package publication | Workflow files only; no remote run or public install verified |

This alpha does not meet the full stable-core acceptance checklist.

Linux x86-64 verification: 11 Rust tests including a real process interruption, browser checks against the Rust API, and a native synthetic PostgreSQL 17.12 / Redis 8.0.2 lab isolated on loopback. See [the measured Linux run](benchmark-linux.json) and [dashboard screenshots](../assets/screenshots/). GitHub CI was not run. No test coverage percentage is claimed.
