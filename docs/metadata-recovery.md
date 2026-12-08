# Review a metadata backup before recovery

```sh
branchstate project backup-metadata --output catalog-copy.sqlite3
branchstate project verify-metadata-backup --input catalog-copy.sqlite3
branchstate project preview-metadata-restore --input catalog-copy.sqlite3
```

Keep the copy outside registered source paths and any shared folders. The copy preserves catalog history only. It does not contain snapshot objects or any working files, database contents, or running service state. Keep a separate backup of those resources; a catalog copy alone is not a recovery strategy.

The review commands take a single, self-contained rollback-mode SQLite copy of up to 256 MiB from the same initialized project. The object's hash and size must match every reference in that backup. BranchState can read an older backup without substituting it for your live catalog. A missing or corrupt object makes verification fail, even if the current catalog no longer refers to it.

The preview compares names by internal identity, so a rename is distinguished from an added or removed branch. `only_in_live` identifies names an older backup wouldn't contain; `only_in_backup` shows names the live catalog no longer contains. A missing working directory means the old catalog refers to a directory that's gone or not usable. Present directories are not checked for service health or data consistency. The preview also reports the backup's active branch and interrupted operation count.

Neither review makes any changes, compares all settings, or confirms that a real restore is safe. The original project must still open so its identity and object store can be checked. Replacing a damaged catalog or rebuilding lost working files is not automated by these commands.

After an interruption, run `branchstate recover inventory` to identify missing or shared working directories and staging retained after an interrupted, aborted, or failed operation. The inventory includes archived branches and provisioned native services. It does not inspect file contents, follow links, test service health, or delete unreferenced data. Unclassified directories may still contain recoverable data and are not safe deletion recommendations.
