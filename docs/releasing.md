# Release checklist

## Before a build

1. Choose the target commit on `main` and review its diff against the previous release. Check outstanding reviews and the [hardware checklist](testing.md#physical-windows-checklist).
2. Align the package name and version in the npm and Cargo manifests, their lockfiles and `src-tauri/tauri.conf.json`. Run `python -B .github/check_versions.py`.
3. Move shipped changes out of **Unreleased** in the [changelog](../CHANGELOG.md). Review the README, download names, supported hardware, settings format and rollback instructions.
4. Confirm the [Windows build](../.github/workflows/windows.yml) and the applicable [dependency audits](../.github/workflows/dependencies.yml) passed for the intended code. Review the license and third-party notices.

## Verify the package

Each Windows job assembles a portable folder for [pull requests that affect the app or package](testing.md#ci-and-security-checks), pushes to `main` and manual runs. It checks the executable version, compares all four copied files with their sources and verifies the SHA-256 file. Missing or extra files fail the build.

To repeat the checks, run `python -B .github/check_portable.py --desktop slint` or `python -B .github/check_portable.py --desktop tauri` from the checkout that staged `portable/`. Keep the original `native/target/release/gliscor-slint.exe` or `src-tauri/target/release/gliscor.exe` alongside `docs/portable.md`, `LICENSE` and `THIRD-PARTY-NOTICES.txt` in that checkout. Rebuilding the executable can change the bytes the verifier compares.

Only push and manual runs upload **Gliscor-Windows-x64** (Slint) and **Gliscor-Tauri-Windows-x64** (fallback). Download the artifact from the exact run you intend to release. Keep the run URL, full commit and package version together.

The extracted folder should contain `Gliscor.exe`, `SHA256.txt`, `README.md`, `LICENSE` and `THIRD-PARTY-NOTICES.txt`. Compare the executable with its checksum using [the installation steps](installation.md#verify-the-download). Check the executable version from that folder.

```powershell
(Get-Item -LiteralPath .\Gliscor.exe).VersionInfo.ProductVersion
```

Use a clean Windows profile to verify first launch in Preview, then a backed-up older configuration for upgrade and rollback. Record any untested hardware. Hold the release for unintended system actions, a trapped pointer or lost settings.

## Publish deliberately

Use the [Windows signing workflow](windows-signing.md#release-workflow) to prepare both ZIPs, their signature bundles and checksums. Verify all five files before publishing the draft.

Prepare release notes with the tag, exact commit, build link, changes, upgrade path, known issues and signing status. Give the archive a versioned filename. Calculate the SHA-256 of the final ZIP separately from the executable hash in the archive. Get maintainer approval for the exact tag, files and notes before publishing.

Link both portable ZIPs by tag and keep their verification steps with the downloads. Once the public Microsoft Store listing offers Gliscor for installation, replace the pending notice in the README and release notes with the badge below. Update the installation guide and keep both portable options available.

```markdown
[![Download Gliscor from the Microsoft Store](https://get.microsoft.com/images/en-us%20dark.svg)](https://apps.microsoft.com/detail/9PPQ7Z35G717)
```

After publication, verify both downloads from the release page and check their hashes. Update the README’s portable links and version references. Do not use a temporary Actions artifact URL as a permanent release link.
