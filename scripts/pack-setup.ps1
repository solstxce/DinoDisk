param(
    [string]$Target = "",
    [string]$ArchLabel = "x64",
    [string]$Engine = "slint"
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$version = (Get-Content "package.json" | ConvertFrom-Json).version
if ($Engine -eq "slint") {
    $relDir = if ($Target) { "dinodisk-slint/target/$Target/release" } else { "dinodisk-slint/target/release" }
    $appExe = Join-Path $relDir "dinodisk-slint.exe"
    if (-not (Test-Path $appExe)) {
        throw "Missing $appExe — run 'cargo build --release' in dinodisk-slint/ first."
    }
} else {
    $relDir = if ($Target) { "src-tauri/target/$Target/release" } else { "src-tauri/target/release" }
    $appExe = Join-Path $relDir "dinodisk.exe"
    if (-not (Test-Path $appExe)) {
        throw "Missing $appExe — run 'bun run tauri build' first."
    }
}

# Build custom native Win32 setup stub (target arch) and host pack tool
Push-Location "setup-win"
if ($Target) {
    cargo build --release --bin dinodisk-setup --target $Target
    if ($LASTEXITCODE -ne 0) { throw "Failed to build dinodisk-setup for $Target" }
    $stubExe = "target/$Target/release/dinodisk-setup.exe"
} else {
    cargo build --release --bin dinodisk-setup
    if ($LASTEXITCODE -ne 0) { throw "Failed to build dinodisk-setup" }
    $stubExe = "target/release/dinodisk-setup.exe"
}
cargo build --release --bin pack
if ($LASTEXITCODE -ne 0) { throw "Failed to build pack tool" }
Pop-Location

# Stage app payload (DinoDisk.exe + bundled smartctl)
$outDir = Join-Path $relDir "bundle/custom-setup"
$stageDir = Join-Path $outDir "stage"
if (Test-Path $stageDir) { Remove-Item -Recurse -Force $stageDir }
New-Item -ItemType Directory -Force -Path (Join-Path $stageDir "resources/smartmontools") | Out-Null

Copy-Item $appExe (Join-Path $stageDir "DinoDisk.exe")
Copy-Item "src-tauri/resources/smartmontools/*" (Join-Path $stageDir "resources/smartmontools/")

$outExe = Join-Path $outDir "DinoDisk_${version}_${ArchLabel}-setup.exe"
& "setup-win/target/release/pack.exe" (Join-Path "setup-win" $stubExe) $stageDir $outExe
if ($LASTEXITCODE -ne 0) { throw "Failed to pack custom setup executable" }

Remove-Item -Recurse -Force $stageDir
Write-Output "Built custom setup: $outExe"
