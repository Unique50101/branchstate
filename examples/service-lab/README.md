# Native PostgreSQL and Redis feasibility lab

This separate experiment tests native logical PostgreSQL dumps and Redis/Valkey
RDB portability. It is **not** invoked by the BranchState core and does not
make either database a supported BranchState adapter.

Run as an unprivileged user on Linux or macOS with Python 3.10+ and a matching
PostgreSQL server/client installation. Set PATH so it finds `initdb`, `postgres`,
`pg_isready`, `psql`, `pg_dump` and `pg_restore`. Also put either pair
`redis-server` / `redis-cli` or `valkey-server` / `valkey-cli` on PATH. This
example installs nothing and requires no account, credentials, Docker or cloud
services.

```sh
python3 examples/service-lab/run.py --loopback
```

The run is self-checking. It creates a baseline, independently changes two
copies, restores another copy and verifies rows, constraints, identity
sequence state, string values and ordered list values. It prints measured
artifact byte counts only if every verification passes.

No remote connection or caller-provided connection string is supported. The
tested `--loopback` mode binds only to `127.0.0.1` on OS-selected ports and
requires random per-instance credentials. It authenticates and verifies the
owning server process before applying any fixture writes. A port collision
fails closed. Omit the flag to use private Unix sockets and no TCP listeners.
The lab stops only its child processes and cleans its temporary directory on
normal exit, assertion failure or interruption by Ctrl-C. A force-kill can
leave processes or files behind; each lab server's data path includes the
unique `/tmp/branchstate-lab-*` run directory. Don't use this lab to copy real
application databases, or treat the lab as a security sandbox for processes
running as the same user.

Verified: the loopback example passed on Linux with PostgreSQL 17.12 and Redis
8.0.2. The Unix-socket variant could not be run through in the managed test
environment (socket creation was prohibited).

PostgreSQL uses a full native logical dump for one database, not an
incremental or copy-on-write backup. Redis saves a full native RDB; the
fixture has no TTLs, modules, clusters, AOF, or replicas. Those features, other
server versions, Windows, and cross-service transactional consistency are
not validated by this example.

References: [PostgreSQL pg_dump](https://www.postgresql.org/docs/current/app-pgdump.html),
[PostgreSQL pg_restore](https://www.postgresql.org/docs/current/app-pgrestore.html),
[Redis persistence](https://redis.io/docs/latest/operate/oss_and_stack/management/persistence/).
