# BranchState roadmap

The [development status](docs/development-status.md) is the record of what exists. The following work is not part of the alpha release.

1. Integrate managed PostgreSQL and Redis lifecycles with distinct identities, fixtures, explicit version compatibility and health checks.
2. Support generated, validated Compose environments, then pass the multi-service acceptance workflow with two isolated branches and unaffected unrelated resources.
3. Add SQLite and PostgreSQL schema and keyed row diffs, migration checks and explicit promotion plans.
4. Expand recovery to retain resumable phases, add verified offline export/import, encryption and retention, and conduct a separate durability/security review.
5. Only then expand to more adapters, multi-project daemon, scoped agent workspaces, MergeCrew, SDKs, MCP, GitHub Action and VS Code.
6. Verify Windows, macOS and Linux installations, CI, signed artifacts, registry installs and read-only documentation links. Add the existing UniqueOSS project card and verified entries only then. Do not redesign the site.
