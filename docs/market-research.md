# BranchState market research

**Research date:** 2026-12-08. This is a product landscape, not a verification of BranchState's implemented features. See [development status](development-status.md) for actual support.

## What people can already use

Neon, Xata and SnapshotDB offer real storage-level database branching. SpinDB already provides native local database lifecycle, backups and branches across multiple engines, with a full-copy fallback where reflinks aren't available. Supabase supports complete isolated Supabase preview instances, and also documents local projects for separate worktrees and agents. StackVo explicitly provisions separate branch databases, hostnames and configuration. [Graft](https://github.com/eidos-space/graft) already commits SQLite databases and application files together, making it the closest direct comparison for the proposed first core. None of those are theoretical competitors. See the [comparison and sources](competitor-comparison.md).

The defensible goal is narrower than "Git for everything": **bind supported resources from one development project into a portable, inspectable snapshot, then restore them as a new verified branch with clear consistency guarantees.** The practical demonstration is an application that combines database state and uploads in one reviewable checkpoint. Treat that SQLite-and-files demonstration as a baseline rather than unique. The longer-term differentiator to prove is the same recovery model across different database engines and non-database services, not just broader feature labels. Existing tools can be dependencies or peers instead of being replaced.

## Evidence of the workflow problem

- Supabase publishes a guide for [running a separate local project for every app, worktree, or agent](https://supabase.com/docs/guides/local-development/running-multiple-local-projects). Isolation and port allocation are already user problems, not a unique product invention.
- Docker Compose's [network documentation](https://docs.docker.com/compose/how-tos/networking/) distinguishes project-internal ports from host port assignments. A [reported port-range collision](https://github.com/docker/compose/issues/7188) is an example of local developer friction, not evidence of market size or that all versions have the issue.
- Supabase's [branch troubleshooting guide](https://supabase.com/docs/guides/deployment/branching/troubleshooting) describes reseeding an environment and losing changes from the prior preview branch. A seed is great for a reproducible starting point, but different from a verified checkpoint of changes already made.
- PostgreSQL describes the [scope of a logical dump](https://www.postgresql.org/docs/current/backup-dump.html): a database can be internally consistent without sharing a point in time with other databases or services. This is the technical reason a collection of backups cannot be advertised as a global transaction.

## Adoption test

Start with local developers who already have more than one kind of state: a local app with SQLite and uploads is the smallest good trial, followed by PostgreSQL + Redis + uploads. Compare BranchState against the user's actual baseline (Git worktree, Compose and manual backup scripts). Measure time to create two branches, volume of data read and written, state equality after restoration, and time to recover after interruption. Publish fixture sizes and consistency guarantees next to the measurements. This research does not establish willingness to pay or the size of any market.

Possible next adopters are CI maintainers who need repeatable fixtures and teams issuing temporary agent workspaces. Enterprise interest is an inference: it would depend on auditability, access controls, credential boundaries, data masking, retention and an independently reviewed isolation model. Treat local snapshots as sensitive until anonymization and encryption are real and verified.

## Distribution naming

Proposed source is `Unique50101/branchstate`; proposed package/executable name is `branchstate`. The root's authenticated GitHub connector returned HTTP 404 for the exact repository. That means no readable repository was found by that account at check time, not that creation is guaranteed. Search returned unrelated internal symbols named `BranchState`, such as [codemap's branch pointer module](https://pkg.go.dev/github.com/abdul-hamid-achik/codemap/internal/branchstate); the name isn't globally unique. Public registry observations go in [the comparison's publication checks](competitor-comparison.md#publication-checks). Registry checks do not reserve names or establish trademark clearance.

## Go/no-go gates

1. Two branches can diverge without changing the source.
2. Restoring a snapshot verifies real files and database data, not merely a completion flag.
3. Interrupted operations leave no published incomplete branch; recovery is explicit.
4. Product documentation makes physical-copy, artifact deduplication and native copy-on-write separate concepts.
5. Costs and credentials remain optional for local functionality. Do not add a public product site or list unverified registry packages.
