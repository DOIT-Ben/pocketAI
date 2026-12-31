# Run in a fresh PowerShell 7 process. No install, no public provider requests.
[CmdletBinding()]
param(
    [ValidateRange(1, 20)][int]$Starts = 5,
    [switch]$ReuseBuild
)
$ErrorActionPreference = 'Stop'
if (-not $IsWindows) { throw 'This benchmark requires Windows and WebView2.' }
$env:CUDA_VISIBLE_DEVICES = '-1'
$env:PYTHONUTF8 = '1'
$env:CARGO_NET_OFFLINE = 'true'
$env:CARGO_BUILD_JOBS = '4'
$env:POCKETAI_BENCH = '1'
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--disable-gpu --disable-gpu-compositing --disable-background-networking'
$root = Split-Path -Parent $PSScriptRoot
Set-Location -LiteralPath $root
$target = if ($env:CARGO_TARGET_DIR) {
    [System.IO.Path]::GetFullPath($env:CARGO_TARGET_DIR, $root)
} else {
    Join-Path $root 'src-tauri\target'
}
$env:CARGO_TARGET_DIR = $target
$binary = Join-Path $target 'release\pocketai-v2.exe'

function Invoke-PocketCheck([scriptblock]$Run) {
    & $Run
    if ($LASTEXITCODE -ne 0) { throw "Failed ($LASTEXITCODE) $Run" }
}

if (-not $ReuseBuild) {
    Invoke-PocketCheck { pnpm tauri build --no-bundle --config '{"identifier":"local.pocketbench.cpu20261231"}' }
}
Invoke-PocketCheck { cargo test --locked --manifest-path src-tauri/Cargo.toml --lib local_perf_probes -- --nocapture }
Invoke-PocketCheck { node tools/bench_quickbar.mjs }
Invoke-PocketCheck { python -B tools/bench_dom.py --check }
Invoke-PocketCheck { python -B tools/bench_feedback.py --check }
Invoke-PocketCheck { python -B tools/bench_windows.py $binary 1 --audit --check }
Invoke-PocketCheck { python -B tools/bench_windows.py $binary $Starts --check }
