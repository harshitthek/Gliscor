import hashlib
import tempfile
import unittest
from pathlib import Path

from check_portable import verify


class PortablePackage(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.folder = self.root / "portable"
        self.folder.mkdir()
        for source, name in [
            ("native/target/release/gliscor-slint.exe", "Gliscor.exe"),
            ("docs/portable.md", "README.md"),
            ("LICENSE", "LICENSE"),
            ("THIRD-PARTY-NOTICES.txt", "THIRD-PARTY-NOTICES.txt"),
        ]:
            path = self.root / source
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(source.encode())
            (self.folder / name).write_bytes(path.read_bytes())
        self.digest = hashlib.sha256((self.folder / "Gliscor.exe").read_bytes()).hexdigest()
        (self.folder / "SHA256.txt").write_bytes((self.digest.upper() + "\r\n").encode())

    def test_accepts_the_windows_checksum_format(self):
        self.assertEqual(verify(self.root), self.digest)

    def test_desktops_cannot_be_swapped_even_with_matching_checksums(self):
        tauri = self.root / "src-tauri/target/release/gliscor.exe"
        tauri.parent.mkdir(parents=True)
        tauri.write_bytes(b"tauri fallback")
        with self.assertRaisesRegex(ValueError, "Gliscor.exe differs"):
            verify(self.root, "tauri")
        digest = hashlib.sha256(tauri.read_bytes()).hexdigest()
        (self.folder / "Gliscor.exe").write_bytes(tauri.read_bytes())
        (self.folder / "SHA256.txt").write_text(digest)
        self.assertEqual(verify(self.root, "tauri"), digest)
        with self.assertRaisesRegex(ValueError, "Gliscor.exe differs"):
            verify(self.root)

    def test_rejects_missing_notices_and_unexpected_files(self):
        (self.folder / "settings.json").write_text("{}")
        with self.assertRaisesRegex(ValueError, "settings.json"):
            verify(self.root)
        (self.folder / "settings.json").unlink()
        (self.folder / "THIRD-PARTY-NOTICES.txt").unlink()
        with self.assertRaisesRegex(ValueError, "THIRD-PARTY-NOTICES"):
            verify(self.root)

    def test_rejects_stale_or_empty_documents(self):
        for name in ["README.md", "LICENSE", "THIRD-PARTY-NOTICES.txt"]:
            path = self.folder / name
            original = path.read_bytes()
            with self.subTest(name=name):
                path.write_bytes(b"stale")
                with self.assertRaisesRegex(ValueError, "differs"):
                    verify(self.root)
                path.write_bytes(b"")
                with self.assertRaisesRegex(ValueError, "nonempty"):
                    verify(self.root)
            path.write_bytes(original)

    def test_rejects_a_stale_checksum(self):
        (self.folder / "SHA256.txt").write_text("0" * 64)
        with self.assertRaisesRegex(ValueError, "SHA256"):
            verify(self.root)

    def test_rejects_a_different_executable_even_with_its_own_checksum(self):
        (self.folder / "Gliscor.exe").write_bytes(b"other build")
        (self.folder / "SHA256.txt").write_text(hashlib.sha256(b"other build").hexdigest())
        with self.assertRaisesRegex(ValueError, "Gliscor.exe differs"):
            verify(self.root)
