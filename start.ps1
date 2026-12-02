param([switch]$Background)
$ErrorActionPreference = 'Stop'
$registered = Get-ItemPropertyValue -LiteralPath 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\DeepSeek-Reflex' -Name InstallLocation -ErrorAction SilentlyContinue
$candidates = @(
    if ($registered) { Join-Path $registered 'pocketAI.exe'; Join-Path $registered 'DeepSeek-Reflex.exe' }
    Join-Path $env:LOCALAPPDATA 'Programs\pocketAI\pocketAI.exe'
    Join-Path $env:LOCALAPPDATA 'Programs\DeepSeek-Reflex\DeepSeek-Reflex.exe'
)
$Exe = $candidates | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | Select-Object -First 1
if (-not $Exe) { throw 'pocketAI 尚未安装。' }
$Launch = @{FilePath=$Exe; WorkingDirectory=(Split-Path -Parent $Exe); WindowStyle='Hidden'}
if ($Background) { $Launch.ArgumentList = '--background' }
Start-Process @Launch
