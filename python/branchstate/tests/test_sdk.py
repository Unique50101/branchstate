import json
import os
from pathlib import Path
import sqlite3
from subprocess import run
import sys
from tempfile import TemporaryDirectory
import unittest

from branchstate import BranchState, BranchStateError


class SDKTests(unittest.TestCase):
    def test_validation(self) -> None:
        with TemporaryDirectory() as d:
            with self.assertRaises(ValueError):
                BranchState(binary="branchstate", project_dir=d)
            with self.assertRaises(ValueError):
                BranchState(binary=sys.executable, project_dir=d, config="../outside")
            sdk = BranchState(binary=sys.executable, project_dir=d)
            with self.assertRaises(ValueError):
                sdk.inspect_branch("unregistered path")
            with self.assertRaises(ValueError):
                sdk.create_branch("sandbox", from_branch="main", snapshot="before")
            with self.assertRaisesRegex(ValueError, "project-relative"):
                sdk.verify_metadata_backup("../outside.sqlite3")
            with self.assertRaisesRegex(ValueError, "project-relative"):
                sdk.rehearse_migration("base", resource="db", script="C:/outside.sql")

    @unittest.skipIf(os.name == "nt", "symlink creation may require privileges on Windows")
    def test_config_symlink_not_followed(self) -> None:
        with TemporaryDirectory() as d:
            root = Path(d)
            (root / "config.json").write_text("{}", encoding="utf-8")
            (root / "branchstate.yml").symlink_to("config.json")
            sdk = BranchState(binary=sys.executable, project_dir=d)
            with self.assertRaises(BranchStateError) as ctx:
                sdk.status()
            self.assertEqual(ctx.exception.code, "config_scope")

    @unittest.skipIf(os.name == "nt", "symlink creation may require privileges on Windows")
    def test_recovery_and_migration_input_scope(self) -> None:
        with TemporaryDirectory() as d:
            root = Path(d)
            (root / "real").mkdir()
            (root / "real" / "migration.sql").write_text("select 1;", encoding="utf-8")
            (root / "alias").symlink_to("real", target_is_directory=True)
            sdk = BranchState(binary=sys.executable, project_dir=d)
            for action in (
                lambda: sdk.rehearse_migration("base", resource="db", script="alias/migration.sql"),
                lambda: sdk.preview_metadata_restore("real"),
                lambda: sdk.verify_metadata_backup("missing.sqlite3"),
            ):
                with self.assertRaises(BranchStateError) as ctx:
                    action()
                self.assertEqual(ctx.exception.code, "input_scope")

    @unittest.skipUnless(os.getenv("BRANCHSTATE_TEST_BINARY"), "set real BranchState binary path")
    def test_real_project(self) -> None:
        with TemporaryDirectory() as d:
            root = Path(d)
            (root / "uploads").mkdir()
            fixture = root / "uploads" / "fixture.txt"
            fixture.write_text("before", encoding="utf-8")
            (root / "branchstate.yml").write_text(json.dumps({
                "version": 1,
                "project": {"name": "python-test", "environment": "development"},
                "resources": {"files": {"adapter": "local-files", "path": "uploads"}},
            }), encoding="utf-8")
            client = BranchState(binary=os.environ["BRANCHSTATE_TEST_BINARY"], project_dir=root)
            self.assertTrue(client.validate_config()["valid"])
            self.assertFalse(client.discover()["connected"])
            client.init()
            client.create_snapshot("before")
            self.assertTrue(client.verify_snapshot("before")["verified"])
            client.create_branch("fork", snapshot="before")
            client.restore_to_new_branch("before", "other")
            fixture.write_text("after", encoding="utf-8")
            client.create_snapshot("after")
            self.assertNotEqual(client.diff("before", "after"), client.diff("before", "before"))
            self.assertTrue(client.merge_preview("before", "after", "before")["preview"])
            self.assertTrue(client.checkout("fork", dry_run=True)["preview"])
            self.assertEqual(client.status()["active"], "main")
            client.checkout("fork")
            self.assertEqual(client.status()["active"], "fork")
            self.assertEqual([b["name"] for b in client.list_branches()], ["main", "fork", "other"])
            self.assertEqual(client.storage_status()["objects"], 2)
            with self.assertRaises(BranchStateError) as ctx:
                client.inspect_branch("not-registered")
            self.assertEqual(ctx.exception.exit_code, 1)

    @unittest.skipUnless(os.getenv("BRANCHSTATE_TEST_BINARY"), "set real BranchState binary path")
    def test_real_recovery_and_migration(self) -> None:
        with TemporaryDirectory() as d:
            root = Path(d)
            database = root / "fixture.db"
            db = sqlite3.connect(database)
            db.executescript("create table messages(body text); insert into messages values('base');")
            db.close()
            original = database.read_bytes()
            (root / "branchstate.yml").write_text(json.dumps({
                "version": 1,
                "project": {"name": "python-recovery", "environment": "development"},
                "resources": {"db": {"adapter": "sqlite", "path": "fixture.db"}},
            }), encoding="utf-8")
            binary = os.environ["BRANCHSTATE_TEST_BINARY"]
            client = BranchState(binary=binary, project_dir=root)
            client.init()
            client.create_snapshot("base")
            client.create_branch("fork", snapshot="base")
            run([binary, "--project-dir", d, "project", "backup-metadata", "--output", "backup.sqlite3"],
                check=True, capture_output=True)
            self.assertTrue(client.verify_project()["verified"])
            self.assertFalse(client.verify_metadata_backup("backup.sqlite3")["restored"])
            self.assertEqual(client.preview_metadata_restore("backup.sqlite3")["branches"]["only_in_live"], [])
            self.assertEqual(client.recovery_inventory()["owned_directories_present"], 1)
            (root / "script.sql").write_text("alter table messages add column extra text default 'private-test-value';",
                                             encoding="utf-8")
            result = client.rehearse_migration("base", resource="db", script="script.sql")
            self.assertTrue(result["rolled_back"])
            self.assertEqual([item["name"] for item in result["schema_changes"]], ["messages"])
            self.assertNotIn("private-test-value", json.dumps(result))
            self.assertEqual(database.read_bytes(), original)
