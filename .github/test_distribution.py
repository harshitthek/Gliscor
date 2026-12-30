import hashlib
import json
import os
import shutil
import struct
import tempfile
import unittest
import xml.etree.ElementTree as ET
from pathlib import Path
from unittest.mock import patch
from zipfile import ZipFile

import distribution
import store_test


class DistributionTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.folder = self.root / "distribution"
        self.folder.mkdir()
        self.payload = self.root / "payload"
        self.icons = self.root / "icons"
        self.icons.mkdir()
        for name, size in store_test.LOGOS.items():
            (self.icons / name).write_bytes(b"\x89PNG\r\n\x1a\n" + bytes(8) + struct.pack(">II", size, size))

    def prepare(self, *, checksum=None, extra=False):
        expected = {}
        for desktop in ("Slint", "Tauri"):
            name = f"Gliscor-v0.2-{desktop}-Windows-x64.zip"
            exe = desktop.encode()
            with ZipFile(self.folder / name, "w") as archive:
                archive.writestr("Gliscor.exe", exe)
                archive.writestr("SHA256.txt", checksum or hashlib.sha256(exe).hexdigest())
                for doc in ("README.md", "LICENSE", "THIRD-PARTY-NOTICES.txt"):
                    archive.writestr(doc, doc)
                if extra:
                    archive.writestr("../unexpected", b"")
            expected[name] = hashlib.sha256((self.folder / name).read_bytes()).hexdigest()
        distribution.verify(self.folder, expected, published=False)
        return expected

    def test_published_checksums_are_verified_without_rewriting(self):
        expected = self.prepare()
        distribution.verify(self.folder, expected, published=True)
        sums = self.folder / "SHA256SUMS.txt"
        sums.write_bytes(b"")
        with self.assertRaisesRegex(ValueError, "Published checksums"):
            distribution.verify(self.folder, expected, published=True)
        self.assertEqual(sums.read_bytes(), b"")

    def test_swapped_or_missing_zip_stops_signing(self):
        expected = self.prepare()
        first, second = (self.folder / name for name in expected)
        shutil.copyfile(first, second)
        with self.assertRaisesRegex(ValueError, "digest"):
            distribution.verify(self.folder, expected, published=True)
        second.unlink()
        with self.assertRaisesRegex(ValueError, "two Windows"):
            distribution.verify(self.folder, expected, published=True)

    def test_moved_tag_is_rejected_before_downloading(self):
        with patch.object(distribution, "gh_api", return_value=b'{"object":{"type":"commit","sha":"wrong"}}'):
            with self.assertRaisesRegex(ValueError, "tag target"):
                distribution.collect_published(self.folder)
        self.assertFalse(list(self.folder.iterdir()))

    @patch.dict(os.environ, GITHUB_RUN_ID="123")
    def test_build_uses_current_run_and_preserves_archive_bytes(self):
        blobs = [b"slint", b"tauri"]
        artifacts = [
            {
                "name": name,
                "id": i,
                "digest": "sha256:" + hashlib.sha256(blobs[i]).hexdigest(),
                "expired": False,
            }
            for i, name in enumerate(distribution.ARTIFACTS.values())
        ]
        replies = {
            "actions/runs/123/artifacts": json.dumps({"artifacts": artifacts}).encode(),
            "actions/artifacts/0/zip": blobs[0],
            "actions/artifacts/1/zip": blobs[1],
        }
        with patch.object(distribution, "gh_api", side_effect=replies.__getitem__):
            expected = distribution.collect_build(self.folder, "0.3.0")
            distribution.verify(self.folder, expected, published=False)
            self.assertEqual((self.folder / "Gliscor-v0.3.0-Slint-Windows-x64.zip").read_bytes(), b"slint")
            for invalid in ([], [artifacts[0]] * 2, [dict(artifacts[0], expired=True)]):
                replies["actions/runs/123/artifacts"] = json.dumps({"artifacts": invalid}).encode()
                with self.assertRaisesRegex(ValueError, "one available"):
                    distribution.collect_build(self.folder, "0.3.0")

    def test_unsigned_msix_contains_only_slint_with_a_test_identity(self):
        self.prepare()
        store_test.stage(self.folder, self.icons, self.payload)
        self.assertEqual((self.payload / "Gliscor.exe").read_bytes(), b"Slint")
        manifest = ET.parse(self.payload / "AppxManifest.xml")
        identity = manifest.find("{*}Identity")
        application = manifest.find(".//{*}Application")
        if identity is None or application is None:
            self.fail("Missing test package identity or application")
        self.assertEqual(identity.get("Name"), "Gliscor.PackageTest")
        self.assertEqual(identity.get("Publisher"), "CN=Gliscor Packaging Test")
        self.assertEqual(application.get("Executable"), "Gliscor.exe")
        self.assertEqual(
            {p.name for p in self.payload.iterdir()},
            {"Gliscor.exe", "LICENSE", "THIRD-PARTY-NOTICES.txt", "AppxManifest.xml", "Assets"},
        )
        unpacked = self.root / "unpacked"
        shutil.copytree(self.payload, unpacked)
        store_test.compare(self.payload, unpacked)
        (unpacked / "Gliscor.exe").write_bytes(b"Tauri")
        with self.assertRaisesRegex(ValueError, "Gliscor.exe"):
            store_test.compare(self.payload, unpacked)

    def test_msix_rejects_changed_zip(self):
        names = self.prepare()
        (self.folder / next(iter(names))).write_bytes(b"")
        with self.assertRaisesRegex(ValueError, "ZIP checksum"):
            store_test.stage(self.folder, self.icons, self.payload)

    def test_msix_rejects_bad_executable_hash(self):
        self.prepare(checksum="0" * 64)
        with self.assertRaisesRegex(ValueError, "Gliscor.exe checksum"):
            store_test.stage(self.folder, self.icons, self.payload)

    def test_msix_rejects_unexpected_files(self):
        self.prepare(extra=True)
        with self.assertRaisesRegex(ValueError, "layout"):
            store_test.stage(self.folder, self.icons, self.payload)

    def test_msix_rejects_invalid_icon(self):
        self.prepare()
        (self.icons / "StoreLogo.png").write_bytes(b"")
        with self.assertRaisesRegex(ValueError, "StoreLogo.png"):
            store_test.stage(self.folder, self.icons, self.payload)
