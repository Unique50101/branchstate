# Development status

BranchState is public source under development. There is no public release, published package, marketplace listing, or production readiness claim. Windows, macOS, and Linux passed the [source build and test matrix for commit a06dd52](https://github.com/uniqueopensource/branchstate/actions/runs/48058265965). The native-service acceptance evidence below is narrower than that matrix.

| Area | Implemented and verified scope |
|---|---|
| CLI and isolation | Strict JSON/YAML config, read-only discovery hints, SQLite metadata, advisory lock, operation journal, protected branches, reversible archiving, and new-branch restore. BranchState does not switch Git or silently redirect an application. |
| Storage | SHA-256/zstd object store with artifact deduplication, integrity checks, pinned snapshots, retention preview and safe garbage collection. A metadata backup can be verified against its project's object store without restoring it. Metadata backups do not include snapshot objects or live data. |
| Local files and SQLite | Managed copies, WAL-aware SQLite backup, verified restoration, and plaintext portable bundles. Artifact diff and three-way preview do not apply changes. SQLite can compare schema identifiers, count keyed-row changes, and rehearse a trusted migration on a rolled-back snapshot copy, without returning row values. |
| Compose | `compose plan` gives each isolated branch a stable project name. [`compose render`](compose.md) emits a no-network, read-only job for an explicit local-files mount and a digest-pinned image; it never talks to Docker. The [Linux runtime test](https://github.com/uniqueopensource/branchstate/actions/runs/48058266224) passed for two separate containers, unchanged source data, and verified restore. |
| PostgreSQL, Redis, Valkey | [Managed local adapters](native-services.md) use distinct working directories and temporary app-only credentials on authenticated loopback. `sql-diff` can detect changes to the rendered PostgreSQL schema without returning SQL. The [native acceptance script](../scripts/verify-native-workflow.py) passed on Linux with PostgreSQL 17.12, Redis 8.0.2 and Valkey 8.1.1. Native Windows/macOS service binaries were not tested. |
| Recovery | An interrupted snapshot can be detected, aborted and retried. Unpublished staging is not treated as a working branch. This is not a verified power-loss guarantee or resumable rollback for all operations. |
| Dashboard and local API | Read-only status, ancestry, archive, timeline, journal and storage. [Screenshots](../assets/screenshots/) show a real local workflow. |
| Integrations | Source exists for the [JS/TS SDK](../packages/javascript-sdk/README.md), [Python SDK](../python/branchstate/README.md), [VS Code extension](../packages/vscode-extension/README.md), [GitHub Action](../packages/github-action/README.md) and [read-only MCP server](../packages/mcp-server/README.md). Linux CI exercises the dependency-free integrations against the CLI. Those tests do not certify public registry installs or desktop extension-host behavior. |

## Still open

- Compose-managed database runtimes and application health coordination, additional adapters, and multi-service point-in-time consistency. Current service checkpoints are sequential, not atomic.
- Encryption, automatic metadata restore, migration rehearsals for other adapters, applied merges, broader recovery testing, agent orchestration and stronger host isolation.
- Cross-platform installation from signed release artifacts, external package and marketplace validation, and a wider security and durability review.

The [versioned benchmark evidence](benchmarks/) describes measured Linux SQLite/files fixtures, not native-server or Compose scalability. The [specification audit](spec-audit.md) is a historical baseline, not this living status. Use the [roadmap](../ROADMAP.md) and [stable release checklist](release-checklist.md) for remaining work.
