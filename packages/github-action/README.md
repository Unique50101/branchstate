# BranchState GitHub Action source

This action is source-only. Its input is an already-built, trusted local BranchState CLI. It does not fetch an unpinned binary, run a shell, accept arbitrary CLI arguments, use remote credentials, or modify a project.

In a checked-out BranchState development workflow, after building the CLI:

```yaml
permissions:
  contents: read
# In a job's steps, after checkout and build:
# - uses: ./
#   with:
#     binary: target/debug/branchstate
#     project-dir: tests/fixtures/my-development-project
#     command: validate
```

The example project path is illustrative. Use `target/debug/branchstate.exe` on Windows. For `verify`, supply a snapshot name that was created earlier in the same job using synthetic data. Avoid running a PR-supplied binary with write tokens or secrets. No Marketplace installation is available yet.
