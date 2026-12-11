# Competitor comparison

**Sources checked:** 2026-12-08. Table describes the published products, not a hands-on benchmark. "Different scope" does not mean the upstream product lacks all mechanisms for custom workflows.

| Project | What its maintainers document | Implication for BranchState |
| -- | -- | -- |
| [Neon](https://neon.com/docs/manage/branches) | Child branches are copy-on-write clones of Postgres data on Neon; the child can change without affecting its parent. | Don't compete by claiming a full dump is as fast as native COW. Postgres-native branching is already established. |
| [Supabase Branching](https://supabase.com/docs/guides/deployment/branching) | Separate Supabase environments and credentials, with settings and deployed Edge Functions; base data and storage objects aren't copied by default. [Local multi-project guide](https://supabase.com/docs/guides/local-development/running-multiple-local-projects) covers per-worktree and agent instances. | Close multi-service overlap inside Supabase. Compare portability and consistency semantics, not the existence of isolated environments. |
| [Xata Core](https://xata.io/open-source/xata-core) | Open-source Postgres branching engine with copy-on-write branches. Xata's managed product also offers a [storage-native branching workflow](https://xata.io/postgres-branching). | Open-source, self-hosted and database branching alone aren't differentiators. |
| [SnapshotDB](https://snapshotdb.io/docs/architecture) | Self-hosted-server and hosted workflows; Postgres, MySQL and MongoDB can branch from a replicated source; SQLite starts from a local file or fresh DB on the server. COW requires compatible storage; clients connect to the server. | Direct database-branching overlap across engines. Keep initial BranchState explicitly local and avoid live-production replication in its workflow. |
| [SpinDB](https://github.com/robertjbass/spindb#branching-copy-on-write) | Native database processes across engines; lifecycle, backup/restore and branching; shares blocks on supported filesystems and falls back to full copies elsewhere. | Direct local overlap for databases, including cache engines. The distinguishing trial unifies database **and** application files under one verified manifest. |
| [StackVo](https://github.com/stackvo/stackvo) | Docker development environments with branch-specific hostname, separate database and environment values; desktop UI, CLI and MCP mentioned by the maintainers. | Environment and agent ergonomics overlap; compare versioned resource recovery, not merely provisioning. |
| [Graft](https://github.com/eidos-space/graft) | Local Git-like versioning for SQLite databases and application files, including WAL-aware snapshots, content-addressed chunks, branches, restore, row diff/merge and remote sync. A shared commit does not make external writes transactional. | Closest overlap with an initial SQLite-and-files preview. Compare a verified new-generation restore and the eventual Postgres/Redis support rather than claiming unified SQLite-and-files history is new. |
| [offshoot](https://github.com/sricola/offshoot) and [dbbranch](https://pypi.org/project/dbbranch/) | offshoot records/forks SQLite with a local or compatible object-store backend; dbbranch offers block-deduplicated history across SQLite database files. | Further evidence that SQLite branching and content-addressed snapshots alone are established. |
| [Okteto](https://www.okteto.com/docs) | Full development environments on Kubernetes; [volume snapshots](https://www.okteto.com/docs/core/use-volume-snapshots/) on compatible storage. | Direct whole-environment overlap for Kubernetes users. BranchState's first test runs on a local machine without a Kubernetes cluster. |
| [Compose](https://docs.docker.com/compose/how-tos/project-name/) | Provides per-project naming plus [networks and service discovery](https://docs.docker.com/compose/how-tos/networking/). | Useful orchestration primitive. Isolation needs additional validation for host mounts, explicit names, shared external volumes/networks and published host ports. |
| [Git worktree](https://git-scm.com/docs/git-worktree) | Multiple checkouts linked to one Git repository. | Preserve code association without conflating Git checkout with database or file-store restore. |
| [Dev Containers](https://containers.dev/overview), [Coder](https://coder.com/docs/workspaces/devcontainers), [Nix](https://nix.dev/manual/nix/latest/introduction) | Reproducible development tooling and workspace configuration. | Complementary tools: declaration of the runtime is separate from versioning changing resource contents. |
| [Testcontainers](https://docs.docker.com/testcontainers/), [Dagger](https://docs.dagger.io/), [LocalStack](https://docs.localstack.cloud/) | Disposable dependencies for tests, reproducible pipeline execution, or local cloud-service emulation. | Useful test harnesses or adapters. A fixture or cached build pipeline does not by itself establish an app-consistent snapshot. |
| [Kubernetes namespaces](https://kubernetes.io/docs/concepts/overview/working-with-objects/namespaces/) | Scope names and objects in a shared cluster. | Namespace is an organization boundary, not a full security sandbox or a coordinated backup. |

## Publication checks

| Surface | Exact proposed address or ID | Outcome |
| -- | -- | -- |
| GitHub | [Unique50101/branchstate](https://github.com/uniqueopensource/branchstate) | Root's GitHub API check returned 404; missing or unreadable, not reserved. |
| npm (scoped alternative) | [@unique50101/branchstate](https://registry.npmjs.org/@unique50101%2fbranchstate) | Registry returned 404 on exact lookup; publishing rights and reservations unverified. |
| npm (unscoped) | [branchstate](https://registry.npmjs.org/branchstate) | Registry returned 404 on the exact public lookup. |
| crates.io | [branchstate](https://index.crates.io/br/an/branchstate) | crates.io sparse index returned 404. |
| PyPI | [branchstate](https://pypi.org/pypi/branchstate/json) | PyPI JSON endpoint returned 404. |
| Docker Hub | [unique50101/branchstate](https://hub.docker.com/r/unique50101/branchstate) | Exact public repository lookup returned 404; namespace publication rights unverified. |
| VS Code Marketplace | [uniqueoss.branchstate](https://marketplace.visualstudio.com/items?itemName=uniqueoss.branchstate) | Exact public listing URL returned 404; ability to publish as uniqueoss is not validated. |
| GitHub Marketplace | [BranchState action candidate](https://github.com/marketplace/actions/branchstate) | Candidate page returned 404; repository eligibility and the final Marketplace name are separate. |

No account operations or name reservations were performed for these checks. A 404 is not a substitute for a verified package installation from a published version.
