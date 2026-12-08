# Security model

Use a dedicated trusted local account and private development projects. An authorized user or program with direct access to the project can change the data, metadata, files and process; BranchState cannot isolate that activity. Do not run it against production data or an untrusted checkout.

- The schema only accepts explicitly classified development projects and project-relative local resources. No remote database connections, environment credential expansion, arbitrary hooks, or untrusted artifact import are supported.
- The source tree is read-only to BranchState. Branch and restore materialize into newly created private generation directories. Restores verify artifact lengths and hashes, and check SQLite integrity before the database transaction publishes a branch.
- Symlinks/reparse points, disallowed portable names, overlapping resources, common secret paths, and unsafe SQLite sidecars are rejected. This is not a protection against a same-user adversary swapping filesystem entries concurrently. Keep the project private and stop editing it during capture.
- Backup storage and metadata are plaintext. Hashes verify objects against local metadata, not against an independent signing authority. Secrets with arbitrary names or values inside SQLite aren't detected.
- The operation journal is local and not tamper-evident. An interrupted operation can be marked aborted without exposing an unfinished branch. Unreferenced staging is retained; deletion tools do not touch source or branch trees.
- Dashboard listens on IPv4 loopback only, checks the Host and same-origin headers, offers only read routes, and ships a restrictive content policy. It is not a substitute for operating-system access control. Do not proxy it to a remote interface.
- Preview limits: 64 resources, 20,000 artifact entries, 48 file-directory levels, 512 MiB per artifact, 4 GiB logical per snapshot. These are safety bounds, not throughput or durability guarantees.
