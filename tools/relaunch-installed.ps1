param(
  [string]$ExePath = (Join-Path $env:LOCALAPPDATA "Programs\pocketAI\pocketAI.exe"),
  [string]$Arguments = "",
  [switch]$AllowExisting
)
$ErrorActionPreference = "Stop"

if (-not (Test-Path -LiteralPath $ExePath)) {
  throw "Installed executable not found: $ExePath"
}

$procName = [IO.Path]::GetFileNameWithoutExtension($ExePath)
$existing = @(Get-Process -Name $procName -ErrorAction SilentlyContinue)
if ($existing.Count -gt 0 -and -not $AllowExisting) {
  Write-Output ("Notice: existing $procName process detected (PIDs: " + (($existing | ForEach-Object { $_.Id }) -join ",") + "); launching via desktop shell anyway.")
}

$workDir = Split-Path -Parent $ExePath
$sw = (New-Object -ComObject Shell.Application).Windows()
$hwnd = 0
$desktop = $sw.FindWindowSW(0, 0, 8, [ref]$hwnd, 1)
if ($null -eq $desktop -or $null -eq $desktop.Document -or $null -eq $desktop.Document.Application) {
  throw "Desktop Shell COM proxy (SWC_DESKTOP) is unavailable."
}

$desktop.Document.Application.ShellExecute($ExePath, $Arguments, $workDir, "open", 1)
Start-Sleep 2
Write-Output ("Dispatched detached launch via desktop explorer.exe (DesktopHWND=$hwnd): $ExePath")
