"""Synthetic end-to-end CLI verification. Requires matching native tools on PATH."""
import argparse
import json
import os
import pathlib
import subprocess
import tempfile

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("binary", type=pathlib.Path)
parser.add_argument("--postgres-only", action="store_true", help="Run without Redis or Valkey installed")
options = parser.parse_args()
binary = options.binary.resolve()
args = ["--json"]
cache_ids = () if options.postgres_only else ("cache", "kv")
base_env = {k: v for k,v in os.environ.items() if not k.upper().startswith(("PG","REDIS","VALKEY"))}
config = """version: 1
project: {name: services-demo, environment: development}
resources:
  db: {adapter: postgresql, path: services/db}
  media: {adapter: local-files, path: uploads}
"""
if cache_ids:
    config += "  cache: {adapter: redis, path: services/cache}\n  kv: {adapter: valkey, path: services/kv}\n"

with tempfile.TemporaryDirectory(prefix="branchstate-native-workflow-") as work_root:
    root = pathlib.Path(work_root)
    (root / "branchstate.yml").write_text(config, encoding="utf-8")
    (root / "uploads").mkdir()
    (root / "uploads" / "receipt.txt").write_text("baseline", encoding="utf-8")

    def cli(*cmd):
        p = subprocess.run([str(binary), *args, *cmd], cwd=root, env=base_env,
                          check=True, text=True, capture_output=True, timeout=240)
        return json.loads(p.stdout)

    def service(id, branch, commands):
        with subprocess.Popen([str(binary), *args, "service", "run", id, "--branch", branch, "--show-endpoint"],
                              cwd=root, env=base_env, text=True, stdin=subprocess.PIPE,
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE) as instance:
            try:
                line = instance.stdout.readline()
                if not line:
                    raise RuntimeError("managed service failed to start")
                endpoint = json.loads(line)
                assert endpoint["host"] == "127.0.0.1"
                host, port, user, key = endpoint["host"], str(endpoint["port"]), endpoint["username"], endpoint["password"]
                outs = []
                for command in commands:
                    if id == "db":
                        native = ["psql", "-XAt", "-v", "ON_ERROR_STOP=1", "-h", host, "-p", port,
                                  "-U", user, "-d", endpoint["database"], "-c", command]
                        extra = {"PGPASSWORD": key}
                    else:
                        native = [("redis-cli" if id == "cache" else "valkey-cli"), "--raw", "-h", host,
                                  "-p", port, "--user", user, *command.split()]
                        extra = {"REDISCLI_AUTH": key, "VALKEYCLI_AUTH": key}
                    q = subprocess.run(native, env={**base_env, **extra}, text=True,
                                       capture_output=True, check=True, timeout=15)
                    outs.append(q.stdout.strip())
                return outs
            finally:
                if instance.poll() is None:
                    instance.stdin.write("\n")
                    instance.stdin.flush()
                instance.communicate(timeout=45)
                if instance.returncode != 0:
                    raise RuntimeError("managed service did not exit cleanly")

    cli("init")
    for id in ("db", *cache_ids):
        cli("service","provision",id)
    service("db","main",["create table items(id integer generated always as identity primary key, item text unique); insert into items(item) values('base')"])
    for id in cache_ids:
        assert service(id,"main",["SET item base", "RPUSH events one two"]) == ["OK","2"]
    cli("snapshot","create","--name","base","--allow-nonatomic")
    cli("snapshot","verify","base")
    for branch in ("left","right"):
        cli("branch","create",branch,"--snapshot","base")
        service("db",branch,[f"insert into items(item) values('{branch}')"])
        for id in cache_ids:
            assert service(id,branch,[f"SET item {branch}"]) == ["OK"]
        resources=cli("branch","inspect",branch)["resources"]
        (pathlib.Path(resources["media"])/"receipt.txt").write_text(branch, encoding="utf-8")
    cli("restore","base","--new-branch","restored")
    for branch, key, db_items, media in [("left","left","base,left","left"),("right","right","base,right","right"),("main","base","base","baseline"),("restored","base","base","baseline")]:
        assert service("db",branch,["select string_agg(item,',' order by id) from items"]) == [db_items]
        for id in cache_ids:
            assert service(id,branch,["GET item","LRANGE events 0 -1"]) == [key,"one\ntwo"]
        resources=cli("branch","inspect",branch)["resources"]
        assert (pathlib.Path(resources["media"])/"receipt.txt").read_text(encoding="utf-8") == media

    same_archive = cli("sql-diff", "base", "base", "--resource", "db")
    assert same_archive["adapter"] == "postgresql" and same_archive["schema_changed"] is False
    service("db", "left", ["comment on table items is 'synthetic-comment-not-returned'"])
    cli("snapshot", "create", "--name", "different-rows", "--branch", "left", "--allow-nonatomic")
    assert cli("sql-diff", "base", "different-rows", "--resource", "db")["schema_changed"] is False
    service("db", "left", ["alter table items add column note text default 'synthetic-default-not-returned'"])
    cli("snapshot", "create", "--name", "different-schema", "--branch", "left", "--allow-nonatomic")
    changed = cli("sql-diff", "different-rows", "different-schema", "--resource", "db")
    assert changed["schema_changed"] is True
    assert "synthetic-default-not-returned" not in json.dumps(changed)
    assert "synthetic-comment-not-returned" not in json.dumps(changed)
    assert set(changed) == {"from", "to", "resource", "adapter", "schema_changed", "scope"}
    assert service("db", "main", ["select string_agg(item,',' order by id) from items"]) == ["base"]

native_names = "PostgreSQL, Redis, Valkey" if cache_ids else "PostgreSQL"
print(f"PASS: real CLI provision, authenticated native writes, verified snapshots, independent branches and restored {native_names} and file data.")
print("PASS: PostgreSQL schema comparison detected DDL, ignored row/comment-only changes, and returned no SQL values.")
