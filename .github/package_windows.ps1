param(
    [Parameter(Mandatory)]
    [ValidateSet('slint', 'tauri')]
    [string]$Desktop
)

$ErrorActionPreference = 'Stop'
$executable = if ($Desktop -eq 'slint') {
    'native/target/release/gliscor-slint.exe'
} else {
    'src-tauri/target/release/gliscor.exe'
}
New-Item -ItemType Directory -Path portable
Copy-Item -LiteralPath $executable -Destination portable/Gliscor.exe
$expected = (Get-Content -Raw package.json | ConvertFrom-Json).version
$actual = (Get-Item portable/Gliscor.exe).VersionInfo.ProductVersion
if ($actual -cne $expected) { throw "Executable version $actual differs from $expected" }
Copy-Item -LiteralPath THIRD-PARTY-NOTICES.txt, LICENSE -Destination portable/
Copy-Item -LiteralPath docs/portable.md -Destination portable/README.md
(Get-FileHash portable/Gliscor.exe -Algorithm SHA256).Hash | Set-Content portable/SHA256.txt -Encoding ascii
