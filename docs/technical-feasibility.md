# Technical feasibility and implementation boundaries

**Reviewed:** 2026-12-08. This is a design and verification guide, not an implementation or release claim.

## Lowest-risk core

Use one local Rust engine, a versioned config that names explicitly opted-in development resources, SQLite metadata, and content-addressed storage keyed by SHA-256 of the original content. Compress the stored object separately from its identity. Read-only discovery can report candidates; it must not read or execute arbitrary environment files or connect to inferred services. Use common Rust command execution with parameter vectors, never shell interpolation, when adapters need a binary.

A snapshot manifest should bind a parent, resource identities and adapter versions, file/object digests and sizes, capture timestamps, and consistency classification. Treat a new branch as a staged, unpublished generation. Verify all content and adapter health before visibility. Publish the branch pointer and the operation's outcome in one SQLite transaction. Use an operating-system lock across users of the same metadata store. Distinguish transaction atomicity from filesystem durability: make the files durable before committing the pointer, and define recovery for staged generations and unreferenced objects. See [SQLite atomic commit](https://www.sqlite.org/atomiccommit.html), [SQLite WAL](https://www.sqlite.org/wal.html), and the [OCI descriptor specification](https://github.com/opencontainers/image-spec/blob/main/descriptor.md) for a mature use of digest and byte size metadata.

Recovery tests should prove interrupted operations never advance visible branch pointers to incomplete data. A test that only exits a process is evidence for process interruption, not for power-loss durability across every filesystem. Garbage collection must operate on a stable reference set and coordinate with writers; a dry run with object counts makes destructive cleanup reviewable.

## Adapter contracts

| Adapter | Supported strategy to prove | Do not claim |
| -- | -- | -- |
| Local files | Capture declared paths, hash file bytes, deduplicate at the supported granularity, restore into a separate managed tree, verify sizes and checksums. Initially refuse symlinks, unusual file types and ambiguous names. | A tree captured while different files change is an atomic filesystem snapshot; file/object deduplication is filesystem reflink COW. |
| SQLite | Use [the Online Backup API](https://www.sqlite.org/backup.html) or an equivalently documented safe mechanism; verify the restored DB, including a test with active WAL and known row contents. | Copying the main file of an open WAL database includes every committed row. |
| Postgres | Use [pg_dump](https://www.postgresql.org/docs/current/app-pgdump.html) into a logical archive, [pg_restore](https://www.postgresql.org/docs/current/app-pgrestore.html) into a fresh database under a known local instance. Verify schema, row counts, representative data and sequences with synthetic fixtures. Explicitly gate tool/server versions and scoped credentials before connecting. | Cluster-wide roles/tablespaces or exact source grants are captured by one database dump; copying a live data directory is a supported generic backup; a logical dump is native incremental Postgres backup. |
| Redis | Capture RDB from an explicitly registered managed development instance; verify snapshot completion, validate the artifact and test restored types/values in an isolated instance. Read [Redis persistence guidance](https://redis.io/docs/latest/operate/oss_and_stack/management/persistence/) and [BGSAVE semantics](https://redis.io/docs/latest/commands/bgsave/). | Starting asynchronous persistence proves it finished; TTLs survive back in historical wall-clock time; an unverified module, AOF setup, or cluster works identically. |
| Docker Compose | Start reviewed definitions under a unique project name, with private volumes/networks and deliberate port publication. Validate ownership on cleanup; refuse privileged or shared resources in any strict mode. Read [Compose's trust model](https://docs.docker.com/compose/trust-model/). | Arbitrary Compose files are safe to execute; separate default networks secure agents from a shared host or daemon. |

## Cross-resource consistency

- **Per-resource consistent:** the individual adapter provides a valid transaction snapshot or equivalent guarantee.
- **Non-atomic capture window:** a set of resources verifies independently, but timestamps and writes may differ across them. Record the window and call it non-atomic.
- **Application-coordinated:** only report it when the application cooperates in a quiesce/barrier protocol and relevant in-flight work is covered. Model queues, external effects and failed barriers explicitly. [Chandy and Lamport's original distributed snapshots paper](https://www.microsoft.com/en-us/research/publication/distributed-snapshots-determining-global-states-distributed-system/) motivates this distinction; it is not a drop-in procedure for independent database dump commands.
- **Atomic publication:** a verified manifest and branch pointer become visible together. This is a metadata promise and cannot upgrade capture consistency.

## Local safety and performance

Keep staging and production credentials out of the environment, metadata, diagnostics and export by default. Refuse ambiguous roots, mount/junction or symlink traversal, and unsafe file names; confirm platform-specific behavior, including [Windows reparse points](https://learn.microsoft.com/en-us/windows/win32/fileio/reparse-points). A checkout path does not constrain another process running with the same privileges, so do not advertise a security sandbox. Tenant/shared-host isolation, untrusted working directories and untrusted bundles need a separate security review and boundary.

Benchmark synthetic small and larger workloads separately. Distinguish stored unique object bytes from logical size across snapshots, fresh branch materialization from storage deduplication, and cache hits from cold reads. Report commands, versions, operating system and fixture sizes. Treat cross-platform compatibility, online backup behavior under load, process and power-failure recovery, and throughput as unverified until the corresponding tests actually pass.
