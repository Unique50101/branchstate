"""Create a new synthetic project. Refuses an existing path."""
import pathlib
import shutil
import sqlite3
import sys

target = pathlib.Path(sys.argv[1]).resolve()
target.mkdir(mode=0o700, parents=False, exist_ok=False)
shutil.copyfile(pathlib.Path(__file__).with_name("branchstate.yml"), target / "branchstate.yml")
(target / "uploads").mkdir()
(target / "uploads" / "empty").mkdir()
(target / "uploads" / "demo.txt").write_text("Synthetic warehouse receipt.\n", encoding="utf-8")
with sqlite3.connect(target / "inventory.sqlite3") as db:
    db.executescript("""
        PRAGMA journal_mode=WAL;
        CREATE TABLE inventory (id INTEGER PRIMARY KEY, name TEXT NOT NULL, qty INTEGER CHECK(qty >= 0));
        INSERT INTO inventory VALUES (1,'Paper clips',42),(2,'Pencils',18);
    """)
print(target)
