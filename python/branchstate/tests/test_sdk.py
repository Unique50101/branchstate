import json
import os
from pathlib import Path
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
