# Verify a Windows download

Download one portable ZIP and the matching `.zip.sigstore.json` file from [Gliscor releases](https://github.com/harshitthek/Gliscor/releases). Keep both in the same directory. With [Cosign](https://docs.sigstore.dev/cosign/verifying/verify/) available, run this in PowerShell. For the Tauri download, replace `Slint` with `Tauri`.

```powershell
$zip = 'Gliscor-v0.2-Slint-Windows-x64.zip'
cosign verify-blob --bundle "$zip.sigstore.json" `
  --certificate-identity 'https://github.com/harshitthek/Gliscor/.github/workflows/distribution.yml@refs/heads/main' `
  --certificate-oidc-issuer 'https://token.actions.githubusercontent.com' $zip
if ($LASTEXITCODE) { throw 'Could not verify the Gliscor ZIP' }
```

A successful check ties the ZIP bytes to the Gliscor release workflow on `main`. The portable executables remain unsigned in Windows. Windows may show an unknown publisher. The [SHA-256 check](installation.md#verify-the-download) can detect a corrupted download on its own.

## Release workflow

Run [Windows release signatures and MSIX test](../.github/workflows/distribution.yml) on `main`. Review the source commit before dispatch. The workflow has no release write access. Sigstore records the signing identity and archive digest in its public transparency log.

- **build** runs the Windows tests and package checks, downloads the exact ZIP bytes from the same run and checks GitHub's digests. It signs both archives and generates a GitHub build attestation. Verify a new build with `gh attestation verify $zip --repo harshitthek/Gliscor --signer-workflow harshitthek/Gliscor/.github/workflows/distribution.yml`.
- **published-v0.2** checks the [original tag target](https://github.com/harshitthek/Gliscor/commit/de75ad9d27878e0750cc9af13c51bd4c265583b5), both ZIP hashes from the [original build](https://github.com/harshitthek/Gliscor/actions/runs/52758978730) and the published checksums. It signs those bytes without rebuilding. The signature records a later verification of v0.2, so this path omits build provenance.

Download **Windows-distribution** from the run. For a new release, attach the two ZIPs, both signature bundles and `SHA256SUMS.txt` to a draft before publishing. Publishing locks future release assets and tags. For v0.2, compare all three original files byte for byte and attach only the two new bundles. Verify the public downloads again.

## Microsoft Store packaging test

The **Gliscor-Store-test-unsigned** artifact contains an unsigned Slint MSIX. It uses a test identity and package version 1.0.0.0. The Windows SDK packs it, unpacks it and compares the payload, including the Slint executable, with the staged files. Keep it out of public releases and Store submissions.

Before submission, reserve the app name in Partner Center, replace the test identity and both display names, and choose a Store package version. Check the packaged app on Windows, including settings migration, startup at sign-in, the notification area, touchpad access, child processes and uninstall behavior. Explain why the app needs full trust in the submission. [Microsoft signs the MSIX after certification](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/code-signing-options).
