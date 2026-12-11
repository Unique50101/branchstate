# BranchState

**Branch everything. Experiment without fear.** A local-first application-state branching toolkit from Unique Open Sources. BranchState snapshots SQLite and local files, with optional managed PostgreSQL, Redis and Valkey adapters. Restores go into separate writable environments without overwriting the source.

**Status: source under development; no public release.** This is not a production backup tool or a Git replacement. It needs no login, paid service or cloud account to run. The [source build and test matrix](https://github.com/uniqueopensource/branchstate/actions/runs/48058265965) for `a06dd52` passed on Linux, macOS and Windows. This does not verify installers or native-service operation on all three platforms.

## Quick start

Build from source with Rust, a C toolchain and Node 24:

```sh
npm --prefix packages/dashboard run build
cargo build --release --locked
```

Run the example with Python 3 and Bash:

```sh
BS="$PWD/target/release/branchstate"
mkdir -p "${TMPDIR:-/tmp}/branchstate-demos"
DEMO="$(mktemp -d "${TMPDIR:-/tmp}/branchstate-demos/demo.XXXXXX")"
python3 examples/sqlite-and-files/seed.py "$DEMO/shop"
"$BS" --project-dir "$DEMO/shop" init
"$BS" --project-dir "$DEMO/shop" snapshot create --name baseline --allow-nonatomic
"$BS" --project-dir "$DEMO/shop" snapshot verify baseline
"$BS" --project-dir "$DEMO/shop" branch create experiment --snapshot baseline
"$BS" --project-dir "$DEMO/shop" branch inspect experiment
"$BS" --project-dir "$DEMO/shop" dashboard
```

Open the displayed loopback URL on the machine running the process. Stop it with Ctrl+C. Use the paths printed by **branch inspect** to point your app at the isolated resources. `checkout` only changes BranchState's active context; it does not switch Git, rewrite environment variables, or redirect an existing app.

From your own project, add a [configuration](examples/sqlite-and-files/branchstate.yml), run `branchstate discover --dry-run` for hints, and check it with `branchstate config validate`. Only trusted development data should be registered.

A runnable [synthetic messaging example](examples/messaging-branches/README.md) checks two independent branches and a verified restore for SQLite messages and file attachments.

## Safe iteration

Use `branchstate branch rename experiment payment-test` to change the name without moving files. It preserves the active branch, snapshot associations and child relationships. `branchstate branch protect payment-test` blocks renaming that name; `main` is always protected. This does not set filesystem permissions or prevent writes from your app.

- Use `branchstate branch archive payment-test --yes` to hide an inactive, unprotected branch without deleting its data or snapshots. `branchstate branch archived` lists archived branches, and `branchstate branch unarchive payment-test` brings one back. Archiving does not release disk space or stop a running service.
- Capture a changed branch with `branchstate snapshot create --branch experiment --name changed --allow-nonatomic` and compare with `branchstate diff baseline changed`.
- Restore into a new branch with `branchstate restore baseline --new-branch restored`. The preview never restores over an existing branch.
- Compare three snapshots without applying changes using `branchstate merge base left right --dry-run`. `branchstate sql-diff` reports SQLite schema identifiers or keyed row counts, and can check whether a [PostgreSQL schema changed](docs/native-services.md#compare-postgresql-snapshots) without opening a database connection.
- Rehearse a [trusted SQLite migration](docs/sqlite-migrations.md) using `branchstate migration rehearse baseline --resource database --script migrations/change.sql`. It tests a disposable snapshot copy, checks integrity and foreign keys, and rolls back. It doesn't publish a branch, modify live SQLite, or expose SQL text or rows.
- After a process interruption, use `branchstate recover list` and `branchstate recover preview <operation-id>` to see what an abort would preserve. Use `branchstate recover abort <operation-id> --yes` before retrying. Recovery keeps staging rather than deleting it.
- Run `branchstate project verify` to check project metadata, ancestry for live and archived branches, and every unique object referenced by its snapshots. It doesn't repair state or check live services.
- Protect important snapshots with `branchstate snapshot pin baseline`. `branchstate snapshot retention --keep 5 --dry-run` lists older deletion candidates without removing anything; pins and live or archived branch references are always kept.
- Save a verified catalog copy with `branchstate project backup-metadata --output metadata-copy.sqlite3`. It contains catalog metadata, not snapshot objects or live resource data, and never overwrites an existing file. Automatic metadata restore is not implemented.
- Check an exported copy with `branchstate project verify-metadata-backup --input metadata-copy.sqlite3`. It checks that the catalog belongs to this project and its referenced objects still exist and match. It checks the backup's history, not the current catalog's history, and doesn't restore either one.
- Review a [catalog restore preview](docs/metadata-recovery.md) with `branchstate project preview-metadata-restore --input metadata-copy.sqlite3`. It compares branch and snapshot names and flags missing working directories. It never applies the backup.
- Check reclaimable immutable objects with `branchstate storage gc --dry-run`. `storage gc --yes` discards only objects not referenced by any verified manifest. `snapshot delete <name> --yes` refuses pinned snapshots and snapshots referenced by branches.
- Preview a [Compose project name](https://docs.docker.com/compose/how-tos/project-name/) reserved for an isolated branch with `branchstate compose plan --branch experiment`. This read-only command doesn't find or read existing Compose manifests, connect to Docker, or create anything.
- Generate a [read-only Compose job](docs/compose.md) for a trusted local image and selected branch files with `branchstate compose render`. BranchState only prints the manifest; it doesn't build images or start containers.

## The limits that matter

- SQLite snapshots use the native backup API and include committed WAL changes. Files are captured sequentially: stop writers before capture for a meaningful application checkpoint. No cross-resource transaction guarantee.
- SHA-256 objects are deduplicated and compressed, and checked during restore. This is not native database copy-on-write. Working branch files are separate copies, not a process security boundary.
- The dashboard is read-only and local to the machine. No mutation API, users, remote access or service provisioning. Any same-machine program can reach the loopback listener.
- Optional [managed PostgreSQL, Redis, and Valkey](docs/native-services.md) run with matching local tools on authenticated loopback. Compose-based database runtimes, multi-container coordination and remote services are not supported.
- Export and import verified SQLite/file snapshots using `branchstate export baseline --output baseline.bsnap --allow-plaintext` and `branchstate import baseline.bsnap --name received`. Use a matching config in the destination project. No encryption or signature is provided; treat backups as private.
- Save catalog backups and portable snapshot exports outside both registered source paths and BranchState's managed directory. This keeps them out of later snapshots, but doesn't make a private export safe to share.

[Development status](docs/development-status.md) · [Benchmarks](docs/benchmarks/) · [Security model](docs/security-model.md) · [Market research](docs/market-research.md) · [Roadmap](ROADMAP.md)
