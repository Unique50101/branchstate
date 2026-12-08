# BranchState JavaScript/TypeScript SDK

Unpublished source package for Node.js 22 or newer. Build the BranchState Rust
CLI first. It uses only the local CLI, requires no npm dependency or account, and
accepts an absolute path to an executable you trust and one project directory.
For local checkout use, import the entry point by file path.

```js
import { BranchState } from './packages/javascript-sdk/index.js';

const workspace = new BranchState({
  binary: '/absolute/path/to/branchstate',
  projectDir: '/absolute/path/to/dev-project'
});
console.log(await workspace.status());
await workspace.createSnapshot('before-change');
console.log(await workspace.verifySnapshot('before-change'));
await workspace.restoreToNewBranch('before-change', 'experiment');
```

Use `verifyProject()` and `recoveryInventory()` for read-only checks. For an existing catalog copy, use `verifyMetadataBackup('backup.sqlite3')` or `previewMetadataRestore('backup.sqlite3')`. `rehearseMigration('before-change', {resource: 'database', script: 'migrations/change.sql'})` runs trusted SQL only on a disposable SQLite copy. Backup and migration input paths must be existing project-relative regular files without symlinks.

Methods map to supported CLI commands and return parsed JSON. The wrapper
does not expose a raw command, overwrite, destructive cleanup or merge execution.
It limits output to 4 MiB and reports failures without forwarding CLI stderr.
A timeout or cancellation does not guarantee rollback: inspect the CLI
operation journal before retrying a mutation.

Run `npm test` inside this directory. With `BRANCHSTATE_TEST_BINARY` set to the
absolute path to your binary, it also runs temporary real-project workflows (Node.js 24 in CI).
