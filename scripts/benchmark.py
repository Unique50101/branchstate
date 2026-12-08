"""Small synthetic, offline branch/snapshot/restore benchmark. No pass/fail latency claim."""
import argparse
import json
import os
import pathlib
import platform
import random
import sqlite3
import statistics
import subprocess
import tempfile
import time

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("binary", type=pathlib.Path)
parser.add_argument("--rounds", type=int, default=8, choices=range(2, 31), metavar="2..30")
args = parser.parse_args()
binary = args.binary.resolve()
timings = {k: [] for k in ("snapshot", "branch", "restore")}

with tempfile.TemporaryDirectory(prefix="branchstate-bench-") as temp:
    root = pathlib.Path(temp)
    (root / "branchstate.yml").write_text(
        "version: 1\nproject: {name: benchmark, environment: development}\n"
        "resources:\n  uploads: {adapter: local-files, path: uploads}\n"
        "  database: {adapter: sqlite, path: bench.db}\n", encoding="utf-8")
    folder = root / "uploads"
    folder.mkdir()
    rng = random.Random(20261208)
    for i in range(32):
        (folder / f"file-{i:02}.bin").write_bytes(rng.randbytes(128 * 1024))
    db = sqlite3.connect(root / "bench.db")
    with db:
        db.execute("create table inventory (id integer primary key, name text not null, qty integer not null)")
        db.executemany("insert into inventory values (?, ?, ?)",
                       ((i, f"synthetic-item-{i}", i % 1000) for i in range(10000)))
    db.close()

    def run(*cmd, sample=None):
        t = time.perf_counter()
        out = subprocess.run([str(binary), "--project-dir", str(root), "--json", *cmd],
                             capture_output=True, check=True, text=True)
        if sample:
            timings[sample].append(round((time.perf_counter() - t) * 1000, 3))
        return json.loads(out.stdout)

    run("init")
    baseline = run("snapshot", "create", "--name", "base", "--allow-nonatomic")
    for i in range(args.rounds):
        (folder / "counter.txt").write_text(str(i), encoding="utf-8")
        run("snapshot", "create", "--name", f"run-{i}", "--allow-nonatomic", sample="snapshot")
        run("branch", "create", f"branch-{i}", "--snapshot", "base", sample="branch")
        env = run("restore", "base", "--new-branch", f"restore-{i}", sample="restore")
        with sqlite3.connect(env["resources"]["database"]) as check:
            assert check.execute("select count(*) from inventory").fetchone() == (10000,)
        run("snapshot", "verify", f"run-{i}")
    store = run("storage", "status")

report = {
    "platform": platform.platform(),
    "logical_cpus": os.cpu_count(),
    "dataset": {"local_files": 32, "local_file_bytes": 4 * 1024 * 1024, "sqlite_rows": 10000,
                "initial_snapshot_logical_bytes": baseline["bytes"]},
    "rounds": args.rounds,
    "measurement": "Includes CLI process startup and local warm filesystem caches. No latency guarantee.",
    "milliseconds": {op: {"samples": values, "median": statistics.median(values),
                           "min": min(values), "max": max(values)} for op, values in timings.items()},
    "storage": store,
    "storage_note": "Deduplicated snapshot store only; excludes materialized branch working copies and metadata.",
}
print(json.dumps(report, indent=2))
