# Managed PostgreSQL, Redis and Valkey

These are optional local development adapters. Their native tools must already be installed on a trusted PATH. Validated together on Linux with PostgreSQL **17.12**, Redis **8.0.2**, and Valkey **8.1.1**. Each server, its client, and (for PostgreSQL) dump/restore utilities must match the version used to provision the resource. There is no connection-string field and no ability to adopt a remotely hosted or pre-existing service.

```yaml
version: 1
project: {name: service-demo, environment: development}
resources:
  db: {adapter: postgresql, path: services/db}
  cache: {adapter: redis, path: services/cache}
  kv: {adapter: valkey, path: services/kv}
```

The `services/<id>` value is a logical name. Physical service state is created under BranchState's private managed directory. It is not read from a user-managed service directory.

1. Run `branchstate init`.
2. Run `branchstate service provision db` (repeat for each service resource).
3. Run `branchstate service run db --show-endpoint`. In a private terminal this prints temporary, app-scoped credentials. Keep it open, connect a separate local client, and press Enter to stop. No admin credentials are printed. Do not run this in a terminal whose output is shared or logged.
4. Stop other writers and foreground sessions before `branchstate snapshot create --name baseline --allow-nonatomic`. Then run `branchstate branch create experiment --snapshot baseline`.
5. Run `branchstate service run db --branch experiment --show-endpoint`. The service gets a separate data directory, port and application credentials.
6. Use `branchstate restore baseline --new-branch restored` to make another isolated copy. The source environment is never overwritten.

PostgreSQL capture uses a logical dump. Redis and Valkey use RDB snapshots including native expiration semantics. These are sequential checkpoints, not a distributed transaction. External database dumps are not accepted. Incoming portable bundles are limited to SQLite and files. An OS forced kill may leave service recovery to native tools; normal Enter/EOF stops the owned process and saves cache state. This is intra-user development isolation, not a security boundary against the host account. No Compose lifecycle, remote network exposure, permanent credentials, or automatic services are provided.

For a full disposable Linux verification across all three services and a directory, run `python3 scripts/verify-native-workflow.py target/debug/branchstate` with the validated tools on PATH. It logs no credentials.

## Compare PostgreSQL snapshots

Run `branchstate sql-diff baseline changed --resource db` to see whether the two locally captured snapshots have different rendered schemas. It uses matching PostgreSQL **17.6 or newer 17.x** tools and compares [schema-only output](https://www.postgresql.org/docs/17/app-pgrestore.html) without asking PostgreSQL to execute it. The command opens no database connection and reports only a change flag, not SQL definitions, hashes, or row values. Ownership, grants, and comments are excluded. Rendered order or formatting changes can be reported even when the schemas behave the same. `--table` and row comparisons remain SQLite-only.

To exercise the PostgreSQL and file fixture without installing cache tools, pass `--postgres-only` to the native acceptance script.

The dedicated [native-services workflow](../.github/workflows/native-services.yml) is configured to run this suite on Ubuntu with pinned Debian tools. It builds an isolated test container and runs the synthetic fixture with no external network, publication credentials or persistent test service. A cross-platform source matrix pass is not a result for this dedicated native suite; check the corresponding workflow run.
