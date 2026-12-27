import unittest
from copy import deepcopy

from audit_cargo import audit_args


class CargoAudit(unittest.TestCase):
    def setUp(self):
        self.plugin: dict = {"pkg": "plugin", "dep_kinds": [{"kind": None, "target": "cfg(windows)"}]}
        self.zbus: dict = {"pkg": "bus", "dep_kinds": [{"kind": None, "target": 'cfg(target_os = "linux")'}]}
        self.nodes = [
            {"id": "app", "deps": [self.plugin]},
            {"id": "plugin", "deps": [self.zbus]},
            {"id": "bus", "deps": []},
        ]
        self.packages = [
            {"name": "tauri-plugin-single-instance", "version": "2.5.5", "id": "plugin"},
            {"name": "zbus", "version": "5.19.0", "id": "bus"},
        ]
        self.metadata: dict = {"resolve": {"root": "app", "nodes": self.nodes}, "packages": self.packages}

    def test_only_the_unreachable_advisory_is_excluded(self):
        self.assertEqual(audit_args(self.metadata), ["--ignore", "RUSTSEC-2026-0724"])

    def test_changed_platform_or_build_dependency_restores_full_audit(self):
        for node in (0, 1):
            for key, value in (("kind", "build"), ("target", None), ("target", "")):
                data = deepcopy(self.metadata)
                data["resolve"]["nodes"][node]["deps"][0]["dep_kinds"][0][key] = value
                self.assertEqual(audit_args(data), [])

    def test_another_path_to_either_package_restores_full_audit(self):
        for dep in (self.plugin, self.zbus):
            self.nodes.append({"id": "other", "deps": [dep]})
            self.assertEqual(audit_args(self.metadata), [])
            self.nodes.pop()
        self.zbus["dep_kinds"].append({"kind": None, "target": "cfg(windows)"})
        self.assertEqual(audit_args(self.metadata), [])

    def test_missing_duplicate_or_changed_package_restores_full_audit(self):
        for package in self.packages:
            for packages in ([], [package], [*self.packages, package]):
                self.assertEqual(audit_args({**self.metadata, "packages": packages}), [])
            original = package["version"]
            package["version"] = "6.9.0"
            self.assertEqual(audit_args(self.metadata), [])
            package["version"] = original
