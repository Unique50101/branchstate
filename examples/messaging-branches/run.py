"""Branch and restore a synthetic messaging app using the real BranchState CLI."""
import argparse
from contextlib import closing
import json
from pathlib import Path
import sqlite3
import subprocess
import tempfile


def read_messages(path):
    with closing(sqlite3.connect(path)) as db:
        return db.execute("select id, message from conversation order by id").fetchall()


def demo(binary):
    with tempfile.TemporaryDirectory(prefix="branchstate-messaging-") as directory:
        root = Path(directory)
        (root / "uploads").mkdir()
        (root / "branchstate.yml").write_text(
            """version: 1
project: {name: synthetic-chat, environment: development}
resources:
  messages: {adapter: sqlite, path: conversation.sqlite3}
  attachments: {adapter: local-files, path: uploads}
""",
            encoding="utf-8",
        )
        base_db = root / "conversation.sqlite3"
        with closing(sqlite3.connect(base_db)) as db, db:
            db.execute("pragma journal_mode=WAL")
            db.execute("create table conversation (id integer primary key, message text not null)")
            db.execute("insert into conversation values (?, ?)", (1, "Synthetic baseline"))
        (root / "uploads" / "shared.txt").write_text("Synthetic baseline attachment", encoding="utf-8")

        def cli(*args):
            completed = subprocess.run(
                [str(binary), "--project-dir", str(root), "--json", *args],
                check=True, capture_output=True, text=True, timeout=40,
            )
            return json.loads(completed.stdout)

        def inspect(name):
            raw = cli("branch", "inspect", name)["resources"]
            return Path(raw["messages"]), Path(raw["attachments"])

        cli("init")
        cli("snapshot", "create", "--name", "baseline", "--allow-nonatomic")
        cli("snapshot", "verify", "baseline")
        for name in ("experiment-a", "experiment-b"):
            cli("branch", "create", name, "--snapshot", "baseline")
            db_path, files = inspect(name)
            with closing(sqlite3.connect(db_path)) as db, db:
                db.execute("insert into conversation values (?, ?)", (2, f"Reply in {name}"))
            (files / "shared.txt").write_text(f"Attachment in {name}", encoding="utf-8")
            cli("snapshot", "create", "--name", name, "--branch", name, "--allow-nonatomic")

        cli("restore", "baseline", "--new-branch", "restored")
        for name, expected in (
            ("main", [(1, "Synthetic baseline")]),
            ("experiment-a", [(1, "Synthetic baseline"), (2, "Reply in experiment-a")]),
            ("experiment-b", [(1, "Synthetic baseline"), (2, "Reply in experiment-b")]),
            ("restored", [(1, "Synthetic baseline")]),
        ):
            database, files = inspect(name)
            assert read_messages(database) == expected, name
            expected_file = (
                f"Attachment in {name}" if name.startswith("experiment-")
                else "Synthetic baseline attachment"
            )
            assert (files / "shared.txt").read_text(encoding="utf-8") == expected_file, name
        diff = cli("sql-diff", "experiment-a", "experiment-b", "--resource", "messages", "--table", "conversation")
        assert diff["changed"] == 1 and diff["added"] == 0 and diff["removed"] == 0
        assert cli("project", "verify")["verified"] is True
        print("PASS: independent messages and attachments, unchanged main, verified baseline restore.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path, help="path to a compiled BranchState CLI")
    binary = parser.parse_args().binary.resolve(strict=True)
    demo(binary)
