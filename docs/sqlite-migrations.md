# Rehearse a SQLite migration

Test a trusted development migration before attempting it on a working database:

```sh
branchstate snapshot create --name baseline --allow-nonatomic
branchstate migration rehearse baseline --resource database --script migrations/change.sql
```

`rehearse` checks the snapshot object's digest and materializes a disposable SQLite copy. It runs the script in a transaction, checks SQLite integrity and foreign keys, reports schema object names that changed, and rolls back. It never replaces the source, publishes a branch, or outputs SQL definitions or rows. A script that only changes rows can succeed with no reported schema changes.

The script must be a UTF-8 file within the project, no larger than 256 KiB. The snapshot's SQLite database can be at most 128 MiB. Ordinary table, column, index and row changes are supported. Migration scripts cannot manage their own transactions, use PRAGMAs, attach other databases, export via `VACUUM INTO`, load extensions, or create virtual or temporary tables. Work limits can stop large migrations early. These are safeguards for testing **trusted** development SQL, not a process sandbox for files supplied by an untrusted party.

A passing rehearsal is not a deployment, live workload test, rollback migration, or proof that your application is compatible with the change. Use your normal deployment review and backups before applying a real migration.
