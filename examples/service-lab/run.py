#!/usr/bin/env python3
"""Standalone PostgreSQL and Redis snapshot feasibility lab. No BranchState adapter."""

from __future__ import annotations

import argparse
from contextlib import ExitStack
from dataclasses import dataclass
import json
import os
from pathlib import Path
import secrets
import shutil
import socket
import subprocess
import tempfile
import time


PG_USER = "branchstate_lab"
# Each cluster has its own private socket directory. No TCP listeners use this port.
PG_PORT = "5432"
REDIS_KEY = "lab:theme"


@dataclass(frozen=True)
class Endpoint:
    args: tuple[str, ...]
    env: dict[str, str]


class LabError(RuntimeError):
    pass


def check(ok: bool, what: str) -> None:
    if not ok:
        raise LabError(what)


def resolve_tools() -> dict[str, str]:
    names = ("postgres", "initdb", "pg_isready", "psql", "pg_dump", "pg_restore")
    tools = {name: shutil.which(name) for name in names}
    pairs = (("redis-server", "redis-cli"), ("valkey-server", "valkey-cli"))
    for server, cli in pairs:
        if shutil.which(server) and shutil.which(cli):
            tools["cache-server"], tools["cache-cli"] = shutil.which(server), shutil.which(cli)
            break
    missing = [name for name in names if not tools[name]]
    if "cache-server" not in tools:
        missing.append("redis-server + redis-cli (or valkey-server + valkey-cli)")
    check(not missing, f"Missing native tools on PATH: {', '.join(missing)}.")
    return {name: str(Path(path).absolute()) for name, path in tools.items() if path}


def stop_child(process: subprocess.Popen[bytes]) -> None:
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=8)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait(timeout=5)


def loopback_port() -> str:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as held:
        held.bind(("127.0.0.1", 0))
        return str(held.getsockname()[1])


def private_file(path: Path, contents: str) -> None:
    with os.fdopen(os.open(path, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600), "w") as handle:
        handle.write(contents)


class Lab:
    def __init__(self, root: Path, tools: dict[str, str], stack: ExitStack, loopback: bool):
        self.root, self.tools, self.stack = root, tools, stack
        self.loopback = loopback
        # Do not let pre-configured libpq/Redis inputs target an existing service.
        self.env = {key: value for key, value in os.environ.items() if not key.startswith(("PG", "REDIS", "VALKEY"))}
        self.env.update(HOME=str(root), TMPDIR=str(root), LC_ALL="C", PGCONNECT_TIMEOUT="2")

    def command(
        self, name: str, *args: str, verify: bool = True, extra_env: dict[str, str] | None = None
    ) -> subprocess.CompletedProcess[str]:
        call = subprocess.run(
            [self.tools[name], *args],
            env=self.env | (extra_env or {}), cwd=self.root, stdin=subprocess.DEVNULL,
            capture_output=True, text=True, timeout=40, check=False,
        )
        if verify:
            check(call.returncode == 0, f"{name} failed: {call.stderr.strip() or call.stdout.strip()}")
        return call

    def server(self, name: str, directory: Path, *args: str) -> subprocess.Popen[bytes]:
        with (directory / "server.log").open("xb") as log:
            child = subprocess.Popen(
                [self.tools[name], *args], env=self.env, cwd=directory,
                stdin=subprocess.DEVNULL, stdout=log, stderr=subprocess.STDOUT,
            )
        self.stack.callback(stop_child, child)
        return child

    def wait_ready(self, process: subprocess.Popen[bytes], probe, label: str, log_path: Path) -> None:
        deadline = time.monotonic() + 12
        while process.poll() is None and time.monotonic() < deadline:
            if probe():
                return
            time.sleep(0.08)
        with log_path.open("rb") as log:
            log.seek(max(0, log_path.stat().st_size - 1200))
            details = log.read().decode(errors="replace").strip()
        raise LabError(f"Lab-owned {label} did not become ready: {details or 'no diagnostic output'}")

    def postgres(self, slug: str, dump: Path | None = None) -> Endpoint:
        branch = self.root / ("pg-" + slug)
        branch.mkdir(mode=0o700)
        data = branch / "data"
        if self.loopback:
            password = secrets.token_hex(32)
            pwfile = branch / "bootstrap-pass"
            private_file(pwfile, password + "\n")
            init = ("--auth-local=reject", "--auth-host=scram-sha-256", "--pwfile", str(pwfile))
        else:
            init = ("--auth-local=trust", "--auth-host=reject")
        self.command(
            "initdb", "-D", str(data), *init, "--username", PG_USER, "--locale=C", "--encoding=UTF8"
        )
        if self.loopback:
            pwfile.unlink()
            host, port = "127.0.0.1", loopback_port()
            passfile = branch / "pgpass"
            private_file(passfile, f"{host}:{port}:postgres:{PG_USER}:{password}\n")
            env = {"PGPASSFILE": str(passfile)}
            options = ("-c", "listen_addresses=127.0.0.1", "-c", "unix_socket_directories=")
        else:
            sock_dir = branch / "sock"
            sock_dir.mkdir(mode=0o700)
            host, port, env = str(sock_dir), PG_PORT, {}
            options = ("-c", "listen_addresses=", "-c", f"unix_socket_directories={sock_dir}",
                       "-c", "unix_socket_permissions=0700")
        child = self.server("postgres", branch, "-D", str(data), "-p", port, *options)
        probe = ("-h", host, "-p", port, "-U", PG_USER, "-d", "postgres")
        self.wait_ready(
            child, lambda: self.command("pg_isready", *probe, "-t", "1", verify=False).returncode == 0,
            "PostgreSQL cluster", branch / "server.log",
        )
        endpoint = Endpoint((*probe, "-w"), env)
        pid = self.query(endpoint, "SELECT split_part(pg_catalog.pg_read_file('postmaster.pid'), chr(10), 1)")
        check(pid.stdout.strip() == str(child.pid) and child.poll() is None,
              "PostgreSQL endpoint did not identify the lab-owned process; refusing mutations.")
        if dump is not None:
            self.command(
                "pg_restore", *endpoint.args, "--single-transaction", "--exit-on-error",
                "--no-owner", "--no-privileges", str(dump), extra_env=endpoint.env,
            )
        return endpoint

    def query(self, endpoint: Endpoint, query: str, verify: bool = True) -> subprocess.CompletedProcess[str]:
        return self.command(
            "psql", *endpoint.args, "-XqAt", "-v", "ON_ERROR_STOP=1", "-c", query,
            verify=verify, extra_env=endpoint.env,
        )

    def cache(self, slug: str, snapshot: Path | None = None) -> tuple[Endpoint, Path]:
        branch = self.root / ("cache-" + slug)
        branch.mkdir(mode=0o700)
        data = branch / "dump.rdb"
        if snapshot is not None:
            shutil.copyfile(snapshot, data)
        if self.loopback:
            password = secrets.token_hex(32)
            port = loopback_port()
            settings = branch / "cache.conf"
            private_file(settings,
                         f"bind 127.0.0.1\nport {port}\nprotected-mode yes\nrequirepass {password}\n")
            args = (str(settings),)
            endpoint = Endpoint(("-h", "127.0.0.1", "-p", port, "--raw"), {"REDISCLI_AUTH": password})
        else:
            sock = branch / "cache.sock"
            args = ("--port", "0", "--unixsocket", str(sock), "--unixsocketperm", "700")
            endpoint = Endpoint(("-s", str(sock), "--raw"), {})
        child = self.server(
            "cache-server", branch, *args, "--dir", str(branch), "--dbfilename", data.name,
            "--appendonly", "no", "--save", "", "--daemonize", "no", "--loglevel", "warning",
        )
        self.wait_ready(
            child, lambda: self.command("cache-cli", *endpoint.args, "PING", verify=False,
                                        extra_env=endpoint.env).stdout.strip() == "PONG",
            "Redis-compatible instance", branch / "server.log",
        )
        identity = self.redis(endpoint, "INFO", "server")
        check(f"process_id:{child.pid}" in identity.splitlines() and child.poll() is None,
              "Redis endpoint did not identify the lab-owned process; refusing mutations.")
        return endpoint, data

    def redis(self, endpoint: Endpoint, *words: str) -> str:
        return self.command("cache-cli", *endpoint.args, *words, extra_env=endpoint.env).stdout.strip()

    def exercise(self) -> dict[str, str | int]:
        main = self.postgres("main")
        self.query(main, """CREATE TABLE fixtures (
            id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
            value text NOT NULL UNIQUE);
            INSERT INTO fixtures(value) VALUES ('baseline'), ('unchanged');""")
        dump = self.root / "baseline.dump"
        self.command("pg_dump", *main.args, "--format=custom", "--no-owner", "--no-privileges",
                     "--file", str(dump), extra_env=main.env)
        alpha = self.postgres("alpha", dump)
        beta = self.postgres("beta", dump)
        self.query(alpha, "UPDATE fixtures SET value='alpha' WHERE id=1")
        self.query(beta, "UPDATE fixtures SET value='beta' WHERE id=1")
        restored = self.postgres("restore", dump)
        for endpoint, expected in [(main, "baseline"), (alpha, "alpha"), (beta, "beta"), (restored, "baseline")]:
            row = self.query(endpoint, "SELECT value FROM fixtures WHERE id=1").stdout.strip()
            count = self.query(endpoint, "SELECT count(*) FROM fixtures").stdout.strip()
            check((row, count) == (expected, "2"), "PostgreSQL branch isolation or restore check failed.")
        generated = self.query(restored, "INSERT INTO fixtures(value) VALUES ('next') RETURNING id").stdout.strip()
        check(generated == "3", "PostgreSQL restore did not preserve identity sequence.")
        duplicate = self.query(restored, "INSERT INTO fixtures(value) VALUES ('baseline')", verify=False)
        check(duplicate.returncode != 0 and "duplicate key value violates unique constraint" in duplicate.stderr,
              "PostgreSQL restore did not preserve UNIQUE constraint.")

        cache_main, rdb = self.cache("main")
        check(self.redis(cache_main, "SET", REDIS_KEY, "baseline") == "OK", "Redis fixture write failed.")
        check(self.redis(cache_main, "RPUSH", "lab:events", "one", "two") == "2", "Redis list fixture failed.")
        check(self.redis(cache_main, "SAVE") == "OK" and rdb.stat().st_size > 9, "Redis RDB capture failed.")
        cache_alpha, _ = self.cache("alpha", rdb)
        cache_beta, _ = self.cache("beta", rdb)
        cache_restored, _ = self.cache("restore", rdb)
        check(self.redis(cache_alpha, "SET", REDIS_KEY, "alpha") == "OK", "Redis alpha write failed.")
        check(self.redis(cache_beta, "SET", REDIS_KEY, "beta") == "OK", "Redis beta write failed.")
        for endpoint, expected in [
            (cache_main, "baseline"), (cache_alpha, "alpha"), (cache_beta, "beta"), (cache_restored, "baseline")
        ]:
            check(self.redis(endpoint, "GET", REDIS_KEY) == expected, "Redis branch isolation or restore check failed.")
            check(self.redis(endpoint, "LRANGE", "lab:events", "0", "-1") == "one\ntwo",
                  "Redis restore did not preserve ordered list values.")
        return {
            "postgresql": "verified main, two independently writable copies, restore, UNIQUE and identity",
            "postgresql_dump_bytes": dump.stat().st_size,
            "cache": "verified main, two independently writable copies, string and list restore",
            "cache_rdb_bytes": rdb.stat().st_size,
        }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--loopback", action="store_true",
                        help="use authenticated IPv4 loopback instead of private Unix sockets")
    args = parser.parse_args()
    check(os.name == "posix" and os.geteuid() != 0,
          "Run on a POSIX host as an unprivileged user; native PostgreSQL refuses root.")
    tools = resolve_tools()
    with ExitStack() as stack:
        root = Path(stack.enter_context(tempfile.TemporaryDirectory(prefix="branchstate-lab-", dir="/tmp")))
        result = Lab(root, tools, stack, args.loopback).exercise()
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    try:
        main()
    except (LabError, OSError, subprocess.TimeoutExpired) as error:
        raise SystemExit(str(error)) from None
