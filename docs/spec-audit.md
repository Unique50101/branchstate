# BranchState master-spec audit

**Baseline:** local commit `63a191fc3a6284b82cd756c008676dc9a80e8a42` (`0.1.0-alpha.1` development baseline), audited 2026-12-08. This is a historical code/evidence audit, not a public release or a claim that in-progress work is included. The latest instruction is **stable publication only** and supersedes the master spec's suggestion to publish an alpha if features remain unfinished.

**Stable release decision: not ready.** The baseline proves Linux file and SQLite branching, verified restore into new generations, local artifact integrity, one interrupted snapshot recovery, and a real read-only dashboard. It does not integrate PostgreSQL, Redis or Compose into that workflow, enforce cross-process security isolation, run the full acceptance suite, or verify cross-platform installation. No public release, registry install, or UniqueOSS website deployment is evidenced by this commit.

## How to read the audit

- **Verified**: the numbered requirement is satisfied within its stated baseline scope. It is not certification beyond that scope.
- **Partial**: some required behavior or supporting evidence exists; the note names the gap.
- **Missing**: the core capability is not implemented at this commit. A research lab, detection hint or adjacent CLI feature does not qualify as engine integration.
- **Not verified**: some preparation or code exists, but the required execution or platform result is not confirmed.
- **Blocked / not verified**: an external dependency, access boundary or remote state must be confirmed.

The 111 sections below are not weighted or suitable for calculating a project-completion percentage. The narrower core release gate has its own 22 acceptance checks.

## Verified baseline evidence

| Item | Result at the baseline |
| --- | --- |
| Linux platform | Linux x86-64; optimized Rust build, format check and Clippy with warnings denied passed. |
| Automated tests | **11 Rust tests** passed; TypeScript dashboard build and Node tests passed; Chromium smoke-tested fixture data and real engine state. No measured line or branch coverage percentage. |
| Data correctness | Real synthetic SQLite rows and uploads diverged independently in two branches; source unchanged; isolated restore returned baseline rows and files. Online backup captured committed WAL rows but not uncommitted rows. |
| Recovery and safety | A killed snapshot left no published snapshot; journal blocked another mutation until explicit abort and successful retry. Corrupt content blocked verification/restore/GC. Linux path, symlink, production scope and loopback request checks passed. Not a power-loss, malicious same-user or independent security certification. |
| Service feasibility | Standalone lab passed with PostgreSQL **17.12** and Redis **8.0.2** on authenticated loopback. PostgreSQL rows, unique constraint and identity sequence; Redis strings and ordered lists. Unix-socket test was blocked by the environment; neither service is an engine adapter in this baseline. |
| Local performance | Eight warm samples, 32 files (4 MiB) and 10,000 SQLite rows; median snapshot **40.0 ms**, branch **43.3 ms**, restore **36.2 ms**. Compressed store **4,238,604 B** versus **40,513,544 B** referenced logical snapshot bytes; store includes unreferenced objects, excludes branch working copies and metadata. No performance guarantee. |
| Real UI evidence | Five captures of the running Linux dashboard for overview, branches, snapshots, operations and storage. |
| Outside baseline evidence | No Windows/macOS run, public GitHub CI or repository publication, registry/clean-environment install, signed/SBOM release, or deployed site listing verified. |

Sources in this checkout: [delivery report](delivery-report.md), [development status](development-status.md), [raw benchmark](benchmark-linux.json), [security model](security-model.md), [architecture decision](architecture-decisions/0001-owned-local-generations.md), [Rust workflow tests](../tests/workflow.rs), [service lab](../examples/service-lab/README.md), [dashboard tests and limitations](../packages/dashboard/README.md), [screenshots](../assets/screenshots/) and [CI definition](../.github/workflows/ci.yml). This audit reads and reconciles baseline evidence; it is not a fresh cross-platform test run.

## Core acceptance matrix (master §92)

| Check | Status | Evidence or gap |
| --- | --- | --- |
| 1. Initialize a real local app project | Verified | CLI initializes an actual synthetic SQLite/uploads project, not a mock. |
| 2. Configure or discover PostgreSQL | Missing | Native PostgreSQL worked in the separate lab; no baseline engine resource registration. |
| 3. Configure or discover Redis | Missing | Native Redis worked in the separate lab; no baseline engine resource registration. |
| 4. Register local file storage | Verified | Explicit project-relative file resource validated and used for capture/restore. |
| 5. Provision an isolated environment | Partial | Separate managed SQLite/files working copies; no full service environment. |
| 6. Populate synthetic data | Verified | Synthetic database rows and files used in the integrated engine; cache fixtures lab-only. |
| 7. Create a verified application snapshot | Partial | Verified SQLite/file manifest; no integrated Postgres/Redis snapshot or cross-service consistency. |
| 8. Create two branches from it | Verified | CLI created two SQLite/files branches from one snapshot. |
| 9. Mutate both branches independently | Verified | Test asserts independent SQLite rows and file contents. |
| 10. Leave main unchanged | Verified | Original SQLite rows and source file contents checked. |
| 11. Prevent writes to the other branch | Partial | No shared paths/inadvertent write-through in fixture; same-user processes can intentionally reach another path and services aren't isolated. |
| 12. Compare branch state | Partial | Compare captured artifact hashes/paths, not direct branch or semantic record comparisons. |
| 13. Restore a branch from original snapshot | Partial | Verified restore into a new isolated branch; intentionally no in-place restore or service restoration. |
| 14. Verify restored database contents | Partial | Actual SQLite rows checked; PostgreSQL restore checked only in standalone lab. |
| 15. Verify restored cache contents | Missing | Redis strings/list restoration checked only in lab, not via engine. |
| 16. Verify restored file contents | Verified | Restored bytes match fixture; archive/remote cases not in scope. |
| 17. Start and verify application services | Missing | No engine service startup or Compose application health workflow. |
| 18. Display real dashboard results | Partial | Real API/UI integration for local resources and state; no full multi-service dashboard results. |
| 19. Recover after a controlled interruption | Verified | Killed snapshot, no publication, explicit abort, successful verified retry. |
| 20. Clean up only managed resources | Partial | Safe referenced-object GC tested; no full service/branch generation cleanup test. |
| 21. Install released core package cleanly | Not verified | No published stable package or clean multi-platform installation. |
| 22. Run documented quick start | Partial | Linux test exercises core command sequence; clean released install and multi-service stable walkthrough not verified. |

## Stable gates to close next

1. **Engine integration:** implement PostgreSQL, Redis and reviewed Compose lifecycle with owned identities, unique local resources and readiness checks. Capture database, cache and files from the same declared project, stating how consistency is obtained.
2. **Acceptance and recovery:** make two integrated branches diverge, test source invariance and boundary enforcement, restore verified rows/cache/files, and exercise service errors and interrupted restore and cleanup without touching unrelated resources.
3. **Product verification:** show real operation and service status in the dashboard, prove the exact Linux/Windows/macOS support claims, capture reproducible evidence and document unsupported adapters. Add broader security and supply-chain checks before public distribution.
4. **Stable-only release:** after the gates pass, confirm the exact org repository and publisher rights, run CI on the exact release commit, test installations from verified artifacts, then update the existing UniqueOSS project directory and only actually published package entries. Keep public GitHub releases, registries, marketplaces and site listings untouched until the stable checks are met.

## Audit of all 111 numbered sections

| § | Master section | Baseline status | Evidence and remaining gap |
| ---: | --- | --- | --- |
| 1 | Project identity | Partial | Name, UniqueOSS identity, tagline, MIT license, Rust core and TypeScript UI are present. Complete platform, public repository and cross-platform release are not verified. |
| 2 | Understand the core problem | Verified | Research and product docs describe state that Git alone does not capture and the consequences for reproducibility and isolation. This is a documented problem statement, not a capability claim. |
| 3 | Product vision | Partial | Create, snapshot, select, compare and restore isolated local-file/SQLite branches; no integrated multi-service environment, portable sharing or promoted merge. |
| 4 | Market research before implementation | Partial | Three dated primary-source reports cover major competitors, direct overlap with Graft, technical decisions and exact public-name checks; not a comprehensive sweep of all communities or trademark/publisher clearance. |
| 5 | Development principles | Partial | No required cloud, payment, telemetry or AI; explicit development scope and safe new-generation restore. Metadata upgrades, cross-platform proof and wider recovery are open. |
| 6 | Complete repository architecture | Partial | Rust modules, dashboard package, examples, tests, schemas, assets and docs exist. Not a full adapter/SDK monorepo; no empty crates counted. |
| 7 | Technology stack | Partial | Rust/Serde/Clap/rusqlite/SHA-256/zstd and dependency-free TypeScript dashboard. Native Postgres/Redis utilities are lab-only; no optional snapshot encryption. |
| 8 | BranchState configuration format | Partial | Strict v1 JSON/YAML, JSON Schema, local-path validation and dependency order. No env/secret resolution, limits/templates/inheritance DSL, policies or retention configuration. |
| 9 | Automatic project discovery | Partial | Read-only filename and extension hints for Git, Compose, Firebase, Supabase, SQLite and other known paths. No generated discovery configuration, resource attestation or broad service discovery. |
| 10 | Core application-state engine | Partial | One project root per metadata store, stable IDs, lifecycle, snapshots, comparisons, verification, staging and operation records; no multi-project registry, service lifecycle or cancellation. |
| 11 | Metadata engine | Partial | SQLite metadata v1 includes project, branches, snapshots, journal and transactional publication. Schema upgrades, metadata backup/import and dedicated integrity/recovery tools absent. |
| 12 | Content-addressable storage engine | Partial | SHA-256 immutable objects, zstd compression, verified streamed reads, manifest references, metrics and GC. File/artifact granularity; no chunk store or portable/remote backend. |
| 13 | Incremental snapshots | Partial | Unchanged file/backup artifacts share objects. SQLite capture makes a full backup before deduplication; no page-level incremental database backup or general ancestry/delta API. |
| 14 | Copy-on-write storage | Missing | No native reflinks, filesystem COW or database COW. Independent working copies are physical; immutable-object deduplication is not COW. |
| 15 | Snapshot coordination engine | Partial | Dependency-ordered resource capture and integrity checks; explicit acceptance for multiple resources captured non-atomically. No true cross-service snapshot barrier, quiesce hooks or distributed transaction. |
| 16 | Snapshot management | Partial | Named snapshots, IDs, times, Git commit, source branch, sizes and checksum verification. No pins, user annotations, labels, first-class snapshot ancestry/timing metrics or retention automation. |
| 17 | Restore and rollback engine | Partial | Restore into a new verified generation without touching the source. No selective or in-place restore, checkpointed rollback, service compatibility/capacity or health validation. |
| 18 | Application branching engine | Partial | Create from branch or snapshot, list/inspect, managed isolation, lineage and protected main. No rename, protect command, deletion, portable import or live service credentials. |
| 19 | Branch switching | Partial | Checkout and dry-run select BranchState's active context; managed paths are returned by inspection. No service handoff/health checks, environment file switching or Git switching. |
| 20 | Git integration | Partial | Read-only Git HEAD association in status/snapshot and detection hints. No worktree management, mapping commands, hooks, branch linking/sync or pull-request integration. |
| 21 | PostgreSQL adapter | Missing | Standalone PostgreSQL 17.12 loopback lab verified logical dump/restore, divergent state, uniqueness and identity. The baseline engine has no registered PostgreSQL adapter. |
| 22 | MySQL adapter | Missing | No MySQL discovery, backup/restore, isolation or comparison adapter. |
| 23 | SQLite adapter | Partial | Online backup API, WAL-aware capture, integrity check and isolated restore verified on Linux. Discovery is extension-based; no database-aware schema/data diff or inspection. |
| 24 | MongoDB adapter | Missing | No MongoDB discovery, exports, restore, comparison or isolated lifecycle. |
| 25 | Redis and Valkey adapters | Missing | Redis 8.0.2 standalone authenticated-loopback RDB lab verified strings/lists. No engine Redis/Valkey adapter; Valkey, expiration, modules, clusters, AOF, and Unix-socket run not verified. |
| 26 | Local filesystem adapter | Partial | Recursive file snapshots, hashes, empty directories, executable bit, bounds and portable path/symlink checks; independent restore verified on Linux. Full permissions/timestamps, user exclusions and cross-platform behavior unverified or absent. |
| 27 | Object storage adapter | Missing | No S3 provider, bucket operations, endpoints or object restore. |
| 28 | Firebase adapter | Missing | Firebase path hint only; no Emulator Suite integration, import/export or service management. |
| 29 | Supabase adapter | Missing | Supabase path hint only; no local stack integration, auth/storage/configuration restore or service endpoint generation. |
| 30 | Authentication state management | Missing | No supported authentication fixture adapter or capability model; no production identity/session cloning. |
| 31 | Message queue adapters | Missing | No RabbitMQ/Kafka lifecycle, definitions, offsets, capture or replay. |
| 32 | Docker integration | Missing | Dockerfile hint only; no Docker runtime discovery, provisioning, health checks or cleanup. |
| 33 | Docker Compose orchestration | Missing | Compose file hint only; no generated override, branch project/network/volume, lifecycle or application startup. |
| 34 | Kubernetes integration | Missing | No Kubernetes capability detection, namespace, PVC/snapshot or manifest integration. |
| 35 | Environment variable management | Missing | No env/secret references, per-branch endpoints, redacted exports or ENV commands. Existing user .env stays untouched. |
| 36 | Resource isolation engine | Partial | Independent materialized filesystem/SQLite paths verified with divergent rows and file edits. No runtime credentials/network separation, same-user cross-write enforcement or security sandbox. |
| 37 | Port allocation manager | Missing | Dashboard can obtain an OS-assigned loopback port. No persistent branch service port allocator/reservations or collision recovery. |
| 38 | Resource dependency graph | Partial | Explicit dependencies, validation, cycle rejection and topological processing for supported resources. No service graph discovery/UI, parallel scheduler, dependency health/start/stop. |
| 39 | State comparison engine | Partial | Diff selected snapshots by artifact hash/path; requires snapshots for branch state and has no semantic DB comparisons. |
| 40 | Database schema comparison | Missing | No schema diff or introspection comparison commands. |
| 41 | Database data comparison | Missing | No row/cell/collection data comparisons or sampling; SQLite comparison is byte/artifact-level. |
| 42 | File and object comparison | Partial | File entries classify added, removed and changed artifacts in CLI. No text hunks, rename logic, object-store comparisons or dashboard side-by-side. |
| 43 | Three-way conflict detection | Partial | Three-snapshot preview detects conflicting artifact changes. No schema/row/service conflicts or generalized resolution persistence. |
| 44 | Safe merge and promotion engine | Partial | Mandatory dry-run only; no applying merges, approving resolutions, promotion allowlists, policy or rollback. |
| 45 | Database migration verification | Missing | No migration runner or pre/post validation workflow; feasibility lab schema assertions are not migration verification. |
| 46 | Crash recovery engine | Partial | Durable journal; an actual stopped snapshot stayed unpublished and was aborted/retried. No resume, automated stage pruning, general rollback or power-loss testing. |
| 47 | Concurrency and locking | Partial | Exclusive advisory process lock and metadata transactions. No scoped concurrent operations, jobs scheduler, distributed locking or exhaustive contention tests. |
| 48 | Background service and daemon | Missing | Foreground loopback dashboard command only; no managed background daemon, IPC or lifecycle control. |
| 49 | Complete command-line interface | Partial | Working commands for discovery, config, status, branches, checkout, snapshots, restore, artifact diff, merge preview, GC, recovery and dashboard. Missing groups include services, agents, migration, portability and project registry. |
| 50 | Professional terminal experience | Partial | Clap help, compact/prettified JSON and readable errors. No full human tables, progress bars, cancellation, completion generation or structured exit taxonomy. |
| 51 | Local interactive dashboard | Partial | Local responsive read-only UI reads actual engine data; no paid services or tracking. No full interactive controls, theme switching or accessibility certification. |
| 52 | Dashboard navigation | Partial | Overview, Branches, Snapshots, Operations and Storage only; no misleading pages for unimplemented tools. |
| 53 | Dashboard overview | Partial | Actual branch, snapshot, object and stored-byte counts with recent events/snapshots. No service health, project fleet, trend analytics or deduplication detail in the UI. |
| 54 | Visual branch graph | Partial | Actual parent/child and source snapshot tree. No zoom/pan, merge edges, protected/failure history or interactive comparison. |
| 55 | Snapshot timeline and time machine | Partial | Timeline reports names, times, branches, consistency, counts and sizes. No restore/pin/verify from UI or full ancestry/details. |
| 56 | State explorer | Missing | No unified data/content explorer; branch tree and artifact CLI are not a database/file inspector UI. |
| 57 | Differences dashboard | Missing | CLI artifact diff only; no selection, resource filtering/export or UI compare. |
| 58 | Conflict resolution dashboard | Missing | CLI three-way dry run only; no interactive conflict resolution or recovery-backed apply. |
| 59 | Storage dashboard | Partial | Actual object count and on-disk compressed-object bytes; CLI additionally reports logical bytes and verifies referenced objects before GC. No dashboard history, largest snapshots, free disk or GC controls. |
| 60 | Operation monitoring | Partial | Real recent operation records, timestamps, status and periodic refresh. No live execution stages, percent progress, logs or cancel controls. |
| 61 | AI agent environment isolation | Missing | No agent environments, security boundaries or sandbox; file resource isolation is not agent isolation. |
| 62 | AI agent environment commands | Missing | No agent create/list/stop/delete commands. |
| 63 | AI agent safety controls | Missing | No agent sandbox policy, credential restrictions, allow/deny, egress enforcement or agent audit features. |
| 64 | MergeCrew integration | Missing | No MergeCrew adapter or integration tests. |
| 65 | Resource-aware scheduler | Missing | No job/agent scheduler, per-branch quotas or resource reservations. |
| 66 | Automatic checkpoints | Missing | Manual named snapshots only; no triggers, automatic checkpoints, schedules or hooks. |
| 67 | Portable environment export | Missing | No portable environment export; local snapshot manifests are not distributable bundles. |
| 68 | Portable environment import | Missing | No portable environment import or validation of outside bundles. |
| 69 | Data anonymization | Missing | No anonymization, masking rules or fixture transformation. Intended for trusted development/synthetic state. |
| 70 | Snapshot encryption | Missing | No at-rest encryption, key custody, unlock or rotation. SHA-256 is integrity, not confidentiality. |
| 71 | Storage retention policies | Missing | No keep-last, age, pinning, auto-prune or scheduled retention policy. |
| 72 | Garbage collection | Partial | Verified-reference mark/delete with dry run and explicit confirmation; test preserves live objects. No branch-directory cleanup, interrupted GC injection or retention automation. |
| 73 | Remote storage support | Missing | No remote object store, synchronization or remote credential handling. |
| 74 | Team collaboration | Missing | No collaborators, access roles, version exchange, remote registry or shared audit. |
| 75 | Plugin and adapter SDK | Missing | No published extensibility/adapter SDK, plugin loader or API stability contract. |
| 76 | JavaScript and TypeScript SDK | Missing | No JavaScript/TypeScript client SDK; dashboard code is not a distributable SDK. |
| 77 | Python SDK | Missing | No Python SDK; Python fixture scripts are not a client package. |
| 78 | Local API | Partial | Read-only loopback GET /api/v1/status with Host/origin checks, content policy and method rejection; no CRUD, authentication boundary, events or agent endpoints. |
| 79 | Event system | Partial | Structured operation journal polled by UI; no event publisher, subscriptions, retention controls or hooks. |
| 80 | GitHub Action | Missing | CI workflow only, not a reusable/custom BranchState GitHub Action or Marketplace listing. |
| 81 | VS Code extension | Missing | No VS Code extension, VSIX, extension tests or listing. |
| 82 | MCP server | Missing | No MCP server or tools. |
| 83 | Security architecture | Partial | Security model documents restrictive config/paths, source-safe restoration, content checks, local API and same-user limits. No independent audit, comprehensive threat review or encrypted artifacts. |
| 84 | Production environment protection | Partial | Only explicitly labeled development resources, no remote service connection, new-generation restore and protected main. Service ownership, credential separation and production deny policies for later adapters remain unproved. |
| 85 | Audit logging | Partial | Bounded local operation history with IDs, target, kind, timestamps and status. No actor/authorization trail, retention/export or tamper-evident audit. |
| 86 | Performance and scalability | Partial | Bounded streaming/local limits and measured fixture. No long-run, sustained concurrency, service scale, large-file or human-laptop benchmarks. |
| 87 | Benchmarking | Partial | Reproducible Linux CLI benchmark with raw samples, fixture/host metadata and storage scope. Only eight samples per operation; no p95 or multi-service/platform trends. |
| 88 | Cross-platform support | Not verified | Linux x86-64 tested; Windows/macOS declared in CI matrix but not verified, Linux ARM and other targets not tested. |
| 89 | Comprehensive automated testing | Partial | 11 Rust tests plus dashboard Node/Chromium tests and separate service lab. Coverage percentage, SDK/extension/MCP, migration, fuzz and full-platform suites unavailable. |
| 90 | Required failure-injection tests | Partial | Real process kill and corrupt blob cases among baseline checks. No complete service/port failures, partial import, interrupted promotion/GC/restore or disk/power-failure matrix. |
| 91 | Security testing | Partial | Config/production/path/secret checks, symlink rejection, digest tampering tests and browser-facing route restrictions. No exhaustive OS-level, adversarial audit or comprehensive test matrix. |
| 92 | Core acceptance tests | Partial | SQLite/files end-to-end subset passes; see 22-item evidence matrix below. Not a stable core acceptance pass. |
| 93 | Example applications | Partial | Runnable seeded SQLite+files and standalone native Postgres/Redis lab. No full-stack, e-commerce/messaging, agent fleet or microservice orchestration examples. |
| 94 | Real screenshots and demonstration videos | Partial | Five authentic Linux dashboard screenshots and real browser verification. No full CLI/service/agent/extension/CI screenshot suite or videos. |
| 95 | Professional branding | Partial | Original monochrome SVG/PNG and local dashboard identity. No extension icon package or verified repository social preview. |
| 96 | Professional documentation | Partial | README, design/security/market/status/benchmarks/roadmap/checklist and dashboard docs present. Missing many section-specific guides, full threat and review records. |
| 97 | Beginner-friendly quick start | Partial | Runnable seeded source-build Linux quick start and tested constituent CLI flow. No clean registry/native install on multiple supported OSes. |
| 98 | Professional GitHub README | Verified | Professional local README with working commands, limits, links and UniqueOSS branding. The exact file is committed locally; publication is tracked separately in §99. |
| 99 | GitHub repository setup | Blocked / not verified | Local Git history and repo files provided. Proposed org repository unverified (authenticated read 404); remote creation/push, topics, branch protections, discussions and settings unverified. |
| 100 | CI/CD workflows | Not verified | CI definition targets Linux/macOS/Windows. No remote workflow run; did not verify release workflows, artifact uploads or hosted platform results. |
| 101 | Release engineering | Partial | Local source and Linux development artifact previously tested; no public tag, stable build or verified cross-platform package set. Stable-only publication is now required. |
| 102 | Package distribution | Missing | No verified public crates.io, npm, PyPI, GitHub, VS Code Marketplace or container distribution. |
| 103 | Native package verification | Not verified | Local optimized executable verified. Clean-environment native/registry installs, distribution contents for other package formats and publisher verification incomplete. |
| 104 | Software supply-chain security | Partial | Cargo and npm lockfiles, pinned CI actions, minimal CI permissions and disclosure contact. No verified release SBOM/signing/provenance/trusted publishing or comprehensive dependency/license audit. |
| 105 | UniqueOSS project directory and package listings | Partial | Listing handoff copy prepared. No UniqueOSS project directory change/deployment or verified package listings. No new site. |
| 106 | Development phases | Partial | Part of foundations, branching, reliability, product UI and diff shipped as code; broad adapters, orchestration, ecosystem and public distribution not finished. |
| 107 | Long-term development management | Partial | Roadmap, development status, ADR and release checklist exist. No technical-debt register, remote issue/milestone plan or complete feature-verification matrix until this audit. |
| 108 | Definition of done | Partial | Local core is real, committed and tested. Full project definition of done fails for incomplete functionality, integration, negative cases and release evidence. |
| 109 | Stable release requirements | Missing | Stable release requirements are not met. Do not publish a preview, alpha, beta or a misleading stable release. |
| 110 | Final delivery report | Partial | Baseline delivery report contains commit-era evidence and limitations. Public install, workflows, package links, full security report, coverage and release artifacts aren't established. |
| 111 | Final execution instructions | Partial | Research, local engine, syntax/CLI tests, verified isolated synthetic state and interrupted recovery were executed. Full implementation and stable release remain open. |
