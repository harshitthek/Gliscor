"""Exercise the version check against each independent Cargo lockfile."""

import shutil
import tempfile
import unittest
from pathlib import Path

from check_versions import verify


class CoreVersions(unittest.TestCase):
    def test_each_project_requires_the_same_local_core(self):
        source = Path(__file__).resolve().parents[1]
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            projects = ("crates/gliscor-core", "src-tauri", "native")
            for project in projects:
                (root / project).mkdir(parents=True)
                for filename in ("Cargo.toml", "Cargo.lock"):
                    shutil.copyfile(source / project / filename, root / project / filename)
            for filename in ("package.json", "package-lock.json", "src-tauri/tauri.conf.json"):
                shutil.copyfile(source / filename, root / filename)

            version = verify(root)
            for project in projects:
                lock = root / project / "Cargo.lock"
                original = lock.read_text(encoding="utf-8")
                entry = f'name = "gliscor-core"\nversion = "{version}"'
                for bad in (
                    'name = "gliscor-core"\nversion = "999.0.0"',
                    entry + '\nsource = "registry+https://example.invalid"',
                ):
                    with self.subTest(project=project, entry=bad):
                        lock.write_text(original.replace(entry, bad), encoding="utf-8")
                        with self.assertRaisesRegex(ValueError, f"{project}/Cargo.lock"):
                            verify(root)
                lock.write_text(original, encoding="utf-8")
