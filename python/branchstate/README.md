# BranchState Python SDK

Unpublished source package for Python 3.10 or newer. It wraps a locally built,
trusted BranchState Rust binary. It has no Python runtime dependencies, requires
no hosted service, and scopes all commands to one selected development project.

```sh
# From checkout root, use the local package without publishing anything.
python -m pip install ./python/branchstate
```

```python
from pathlib import Path
from branchstate import BranchState

workspace = BranchState(
    binary=Path("/absolute/path/to/branchstate"),
    project_dir=Path("/absolute/path/to/dev-project"),
)
print(workspace.status())
workspace.create_snapshot("before-change")
print(workspace.verify_snapshot("before-change"))
workspace.restore_to_new_branch("before-change", "experiment")
```

Read-only checks are available with `verify_project()` and `recovery_inventory()`. Use `verify_metadata_backup("backup.sqlite3")` and `preview_metadata_restore("backup.sqlite3")` for an existing catalog copy. `rehearse_migration("before-change", resource="database", script="migrations/change.sql")` checks trusted SQL on a disposable SQLite copy, never a working database. Backup and migration arguments must be project-relative existing files, without symlinks.

Calls return JSON data. The SDK does not expose arbitrary commands, overwrite,
destructive cleanup or merge execution. CLI stderr is never returned from the
wrapper. A timeout does not guarantee rollback; inspect the CLI operation
journal before retrying a mutation.

Tests from this directory: `PYTHONPATH=src python -m unittest discover -s tests`.
Set `BRANCHSTATE_TEST_BINARY` to an absolute binary path for real CLI integration.
