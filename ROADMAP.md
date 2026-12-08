# BranchState roadmap

See [development status](docs/development-status.md) for working capabilities and verified evidence. Public source is not a public release.

1. Maintain Linux acceptance coverage for managed PostgreSQL, Redis and Valkey. Validate native installation and health separately on other platforms.
2. Build on verified read-only Compose jobs with deliberate writable state mapping and application health checks for development fixtures.
3. Extend SQL diffs beyond SQLite row counts and PostgreSQL's rendered-schema flag. Add migration rehearsals and keep promotion explicitly reviewed.
4. Expand recovery beyond abort/retry, validate automated metadata restore before offering it, add encrypted portability and retention enforcement, and test interrupted operations across failure modes.
5. Extend safe local integration surfaces, add adapters as their semantics can be verified, and test scoped agent workflows, MergeCrew integration and multi-project coordination.
6. Before the first public release, verify the stable acceptance gates, signed artifacts, clean installs and publication accounts. Update the existing UniqueOSS directory card and package listings only after actual publication is verified.
