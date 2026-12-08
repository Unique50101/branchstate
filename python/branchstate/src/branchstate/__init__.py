"""Local SDK for a trusted BranchState executable and development project."""
from __future__ import annotations

from json import JSONDecodeError, loads
from os import PathLike, name as os_name
from pathlib import Path
import re
from stat import S_ISDIR, S_ISREG, S_ISLNK
from subprocess import DEVNULL, PIPE, Popen, TimeoutExpired
from threading import Thread
from typing import TypeAlias, cast

__all__ = ["BranchState", "BranchStateError", "JsonValue"]
JsonValue: TypeAlias = "None | bool | int | float | str | list[JsonValue] | dict[str, JsonValue]"
_MAX_BYTES = 4 * 1024 * 1024


class BranchStateError(RuntimeError):
    def __init__(self, code: str, message: str, exit_code: int | None = None) -> None:
        super().__init__(message)
        self.code = code
        self.exit_code = exit_code


def _id(value: str, label: str) -> str:
    if not isinstance(value, str) or not re.fullmatch("[a-z0-9][a-z0-9_-]{0,63}", value):
        raise ValueError(f"{label} must contain 1–64 lowercase letters, digits, underscores, "
                         "or hyphens and start with a letter or digit")
    return value


def _project_file(value: str, label: str) -> str:
    if not isinstance(value, str) or not 1 <= len(value) <= 512 or not all(
        re.fullmatch("[a-zA-Z0-9_][a-zA-Z0-9._-]*", part) for part in value.split("/")
    ):
        raise ValueError(f"{label} must be a project-relative filename")
    return value


def _scope(root: Path, filename: str, code: str, *, optional: bool = False) -> None:
    message = "The file must be a regular file inside the project without symlinks."
    parts = filename.split("/")
    candidate = root
    for i, part in enumerate(parts):
        candidate /= part
        try:
            info = candidate.lstat()
        except FileNotFoundError:
            if optional:
                return
            raise BranchStateError(code, message) from None
        except (OSError, RuntimeError):
            raise BranchStateError(code, message) from None
        expected_type = S_ISREG if i == len(parts) - 1 else S_ISDIR
        if (S_ISLNK(info.st_mode) or getattr(info, "st_file_attributes", 0) & 0x400
                or not expected_type(info.st_mode)):
            raise BranchStateError(code, message)
        try:
            resolved = candidate.resolve(strict=True)
        except (OSError, RuntimeError):
            raise BranchStateError(code, message) from None
        if not resolved.is_relative_to(root):
            raise BranchStateError(code, message)


class BranchState:
    def __init__(self, *, binary: str | PathLike[str], project_dir: str | PathLike[str],
                 config: str = "branchstate.yml", timeout: float = 10) -> None:
        executable, directory = Path(binary), Path(project_dir)
        if not executable.is_absolute() or not directory.is_absolute():
            raise ValueError("binary and project_dir must be absolute paths")
        self._binary, self._root = executable.resolve(strict=True), directory.resolve(strict=True)
        if not self._binary.is_file() or not self._root.is_dir():
            raise ValueError("binary must point to a file and project_dir to a directory")
        if os_name == "nt" and self._binary.suffix.lower() != ".exe":
            raise ValueError("binary must be a BranchState .exe on Windows")
        _project_file(config, "config")
        if isinstance(timeout, bool) or not isinstance(timeout, (float, int)) or not 0.1 <= timeout <= 120:
            raise ValueError("timeout must be between 0.1 and 120 seconds")
        self._config, self._timeout = config, timeout

    def _run(self, *args: str, input_file: str | None = None) -> JsonValue:
        _scope(self._root, self._config, "config_scope", optional=True)
        if input_file is not None:
            _scope(self._root, input_file, "input_scope")
        command = [str(self._binary), "--project-dir", str(self._root), "--config", self._config, "--json", *args]
        try:
            child = Popen(command, cwd=self._root, stdin=DEVNULL, stdout=PIPE, stderr=DEVNULL, shell=False)
        except OSError as exc:
            raise BranchStateError("unavailable", "Cannot start the configured BranchState executable.") from exc

        result: list[bytes] = []
        errors: list[OSError] = []
        output = child.stdout
        assert output is not None

        def capture() -> None:
            try:
                data = output.read(_MAX_BYTES + 1)
                result.append(data)
                if len(data) > _MAX_BYTES:
                    child.kill()  # Stop this child process only.
            except OSError as exc:
                errors.append(exc)

        reader = Thread(target=capture, daemon=True)
        reader.start()
        try:
            status = child.wait(timeout=self._timeout)
        except TimeoutExpired as exc:
            child.kill()
            child.wait()
            reader.join(timeout=1)
            if not reader.is_alive():
                output.close()
            raise BranchStateError("timeout", "BranchState exceeded the configured timeout.") from exc
        reader.join(timeout=1)
        if reader.is_alive():
            raise BranchStateError("invalid_result", "BranchState did not close its output stream.")
        output.close()
        if result and len(result[0]) > _MAX_BYTES:
            raise BranchStateError("result_too_large", "BranchState output exceeded the SDK limit.")
        if status != 0:
            raise BranchStateError("cli_failed", "BranchState rejected the operation; run the command locally for details.", status)
        if errors or not result:
            raise BranchStateError("invalid_result", "Could not read the BranchState response.")
        try:
            return cast(JsonValue, loads(result[0]))
        except (JSONDecodeError, UnicodeDecodeError) as exc:
            raise BranchStateError("invalid_result", "BranchState did not return valid JSON.") from exc

    def init(self) -> JsonValue:
        return self._run("init")

    def status(self) -> JsonValue:
        return self._run("status")

    def doctor(self) -> JsonValue:
        return self._run("doctor")

    def verify_project(self) -> JsonValue:
        return self._run("project", "verify")

    def verify_metadata_backup(self, file: str) -> JsonValue:
        input_file = _project_file(file, "backup")
        return self._run("project", "verify-metadata-backup", "--input", input_file, input_file=input_file)

    def preview_metadata_restore(self, file: str) -> JsonValue:
        input_file = _project_file(file, "backup")
        return self._run("project", "preview-metadata-restore", "--input", input_file, input_file=input_file)

    def discover(self) -> JsonValue:
        return self._run("discover", "--dry-run")

    def validate_config(self) -> JsonValue:
        return self._run("config", "validate")

    def list_branches(self) -> JsonValue:
        return self._run("branch", "list")

    def inspect_branch(self, name: str) -> JsonValue:
        return self._run("branch", "inspect", _id(name, "branch"))

    def list_snapshots(self) -> JsonValue:
        return self._run("snapshot", "list")

    def inspect_snapshot(self, name: str) -> JsonValue:
        return self._run("snapshot", "inspect", _id(name, "snapshot"))

    def verify_snapshot(self, name: str) -> JsonValue:
        return self._run("snapshot", "verify", _id(name, "snapshot"))

    def diff(self, before: str, after: str) -> JsonValue:
        return self._run("diff", _id(before, "before"), _id(after, "after"))

    def merge_preview(self, base: str, left: str, right: str) -> JsonValue:
        return self._run("merge", _id(base, "base"), _id(left, "left"), _id(right, "right"), "--dry-run")

    def storage_status(self) -> JsonValue:
        return self._run("storage", "status")

    def gc_preview(self) -> JsonValue:
        return self._run("storage", "gc", "--dry-run")

    def recovery_status(self) -> JsonValue:
        return self._run("recover", "list")

    def recovery_inventory(self) -> JsonValue:
        return self._run("recover", "inventory")

    def rehearse_migration(self, snapshot: str, *, resource: str, script: str) -> JsonValue:
        input_file = _project_file(script, "migration script")
        return self._run("migration", "rehearse", _id(snapshot, "snapshot"), "--resource", _id(resource, "resource"),
                         "--script", input_file, input_file=input_file)

    def create_snapshot(self, name: str, *, branch: str | None = None,
                        allow_non_atomic: bool = False) -> JsonValue:
        args = ["snapshot", "create", "--name", _id(name, "snapshot")]
        if branch is not None:
            args += ["--branch", _id(branch, "branch")]
        if allow_non_atomic is True:
            args.append("--allow-nonatomic")
        return self._run(*args)

    def create_branch(self, name: str, *, from_branch: str | None = None,
                      snapshot: str | None = None, allow_non_atomic: bool = False) -> JsonValue:
        if from_branch is not None and snapshot is not None:
            raise ValueError("provide from_branch or snapshot, not both")
        args = ["branch", "create", _id(name, "branch")]
        if from_branch is not None:
            args += ["--from", _id(from_branch, "from")]
        if snapshot is not None:
            args += ["--snapshot", _id(snapshot, "snapshot")]
        if allow_non_atomic is True:
            args.append("--allow-nonatomic")
        return self._run(*args)

    def restore_to_new_branch(self, snapshot: str, branch: str) -> JsonValue:
        return self._run("restore", _id(snapshot, "snapshot"), "--new-branch", _id(branch, "new branch"))

    def checkout(self, name: str, *, dry_run: bool = False) -> JsonValue:
        args = ["checkout", _id(name, "branch")]
        if dry_run is True:
            args.append("--dry-run")
        return self._run(*args)
