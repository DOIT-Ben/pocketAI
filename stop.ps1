$ErrorActionPreference = 'Stop'
$registered = Get-ItemPropertyValue -LiteralPath 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\DeepSeek-Reflex' -Name InstallLocation -ErrorAction SilentlyContinue
$paths = @(
    if ($registered) { Join-Path $registered 'pocketAI.exe'; Join-Path $registered 'DeepSeek-Reflex.exe' }
    Join-Path $env:LOCALAPPDATA 'Programs\pocketAI\pocketAI.exe'
    Join-Path $env:LOCALAPPDATA 'Programs\DeepSeek-Reflex\DeepSeek-Reflex.exe'
)
# Only stop this installation, never other processes with a similar name.
Get-Process -Name 'pocketAI','DeepSeek-Reflex' -ErrorAction SilentlyContinue | Where-Object {
    $_.Path -and [IO.Path]::GetFullPath($_.Path) -in $paths
} | ForEach-Object {
    Stop-Process -Id $_.Id -ErrorAction Stop
    if (-not $_.WaitForExit(10000)) { throw 'pocketAI未能及时退出。' }
}
Write-Output 'pocketAI已退出。'
