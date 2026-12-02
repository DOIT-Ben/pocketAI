param([switch]$NoLaunch)
$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
$BuildDir = Join-Path $Root 'webview-host\dist'
$ExeSrc = Join-Path $BuildDir 'pocketAI.exe'
$IconSrc = Join-Path $Root 'webview-host\assets\icon.ico'
$legacyPath = Join-Path $env:LOCALAPPDATA 'Programs\DeepSeek-Reflex'
$reg = Get-ItemPropertyValue -LiteralPath 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\DeepSeek-Reflex' -Name InstallLocation -ErrorAction SilentlyContinue
$InstallDir = if ($reg) { [IO.Path]::GetFullPath($reg) } elseif (Test-Path -LiteralPath (Join-Path $legacyPath 'DeepSeek-Reflex.exe')) { $legacyPath } else { Join-Path $env:LOCALAPPDATA 'Programs\pocketAI' }
$entry = if ((Test-Path -LiteralPath (Join-Path $InstallDir 'DeepSeek-Reflex.exe')) -and -not (Test-Path -LiteralPath (Join-Path $InstallDir 'pocketAI.exe'))) { 'DeepSeek-Reflex.exe' } else { 'pocketAI.exe' }
$ExeDst = Join-Path $InstallDir $entry
function Get-InstalledFile([string]$Name) {
    if ($Name -ceq 'pocketAI.exe') { return $ExeDst }
    if ($Name -ceq 'pocketAI.exe.config') { return $ExeDst+'.config' }
    return Join-Path $InstallDir $Name
}
if (-not (Test-Path -LiteralPath $ExeSrc -PathType Leaf)) { throw "release exe not found: $ExeSrc" }
New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null
$ManagedFiles = @('Microsoft.Web.WebView2.Core.dll','Microsoft.Web.WebView2.WinForms.dll','WebView2Loader.dll','pocketAI.exe.config','WebView2-LICENSE.txt','WebView2-NOTICE.txt','LICENSE','THIRD-PARTY-NOTICES.md','VERSION','icon.ico','pocketAI.exe')
$StageDir = Join-Path $InstallDir ('.update-'+[Guid]::NewGuid().ToString('N'))
$RollbackDir = Join-Path $StageDir 'rollback'
New-Item -ItemType Directory -Path $RollbackDir -Force | Out-Null
$Existing = @()
foreach ($Name in $ManagedFiles) {
    $Source = if ($Name -eq 'icon.ico') { $IconSrc } else { Join-Path $BuildDir $Name }
    if (-not (Test-Path -LiteralPath $Source -PathType Leaf)) { throw "missing build output: $Name" }
    $Staged = Join-Path $StageDir $Name
    Copy-Item -LiteralPath $Source -Destination $Staged -Force
    if ((Get-FileHash -LiteralPath $Staged).Hash -ne (Get-FileHash -LiteralPath $Source).Hash) { throw "staged hash mismatch: $Name" }
    $Destination = Get-InstalledFile $Name
    if (Test-Path -LiteralPath $Destination -PathType Leaf) {
        Copy-Item -LiteralPath $Destination -Destination (Join-Path $RollbackDir $Name)
        $Existing += $Name
    }
}
# A running host may contain an unsent draft. Let it finish before replacing files.
$known = @($ExeDst,(Join-Path $legacyPath 'DeepSeek-Reflex.exe'),(Join-Path $env:LOCALAPPDATA 'Programs\DeepSeekFloat\DeepSeekFloat.exe'),(Join-Path $env:LOCALAPPDATA 'Programs\DeepSeekFloat\DeepSeek.exe'))
$running = Get-Process -Name 'pocketAI','DeepSeek-Reflex','DeepSeekFloat','DeepSeek' -ErrorAction SilentlyContinue | Where-Object {
    $_.Path -and [IO.Path]::GetFullPath($_.Path) -in $known
}
if ($running) { throw '请先处理草稿，并从托盘菜单退出正在运行的小窗。' }
try {
    # Publish the entry executable last. Retain a bounded rollback directory.
    foreach ($Name in $ManagedFiles) {
        $Staged = Join-Path $StageDir $Name
        $Destination = Get-InstalledFile $Name
        if (Test-Path -LiteralPath $Destination -PathType Leaf) {
            # Preserve identical dependencies and atomically replace only changed managed files.
            if ((Get-FileHash -LiteralPath $Staged).Hash -eq (Get-FileHash -LiteralPath $Destination).Hash) { continue }
            [IO.File]::Replace($Staged,$Destination,(Join-Path $StageDir ($Name+'.replaced')))
        } else { [IO.File]::Move($Staged,$Destination) }
    }
} catch {
    foreach ($Name in $ManagedFiles) {
        $Destination = Get-InstalledFile $Name
        if ($Name -in $Existing) { Copy-Item -LiteralPath (Join-Path $RollbackDir $Name) -Destination $Destination -Force }
        elseif (Test-Path -LiteralPath $Destination -PathType Leaf) { Remove-Item -LiteralPath $Destination }
    }
    throw
}
$Desktop = [Environment]::GetFolderPath('Desktop')
$StartDir = Join-Path ([Environment]::GetFolderPath('StartMenu')) 'Programs'
$StartupDir = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Startup'
New-Item -ItemType Directory -Path $StartupDir -Force | Out-Null
$DesktopLnk = Join-Path $Desktop 'pocketAI.lnk'
$StartLnk = Join-Path $StartDir 'pocketAI.lnk'
$StartupLnk = Join-Path $StartupDir 'pocketAI.lnk'
$shell = New-Object -ComObject WScript.Shell
foreach ($shortcutPath in @($DesktopLnk,$StartLnk,$StartupLnk)) {
    if (-not (Test-Path -LiteralPath (Split-Path -Parent $shortcutPath))) { continue }
    $shortcut = $shell.CreateShortcut($shortcutPath)
    $shortcut.TargetPath = $ExeDst
    $shortcut.WorkingDirectory = $InstallDir
    $shortcut.WindowStyle = 1
    $shortcut.Arguments = if ($shortcutPath -eq $StartupLnk) { '--background' } else { '' }
    $shortcut.Description = 'pocketAI：快捷键唤出 / 收起，设置面板调整快捷键'
    $shortcut.Hotkey = ''
    $shortcut.IconLocation = Join-Path $InstallDir 'icon.ico'
    $shortcut.Save()
    $registration=Start-Process -FilePath $ExeDst -ArgumentList ('"--register-shortcut='+$shortcutPath+'"') -WindowStyle Hidden -Wait -PassThru
    if($registration.ExitCode -ne 0){throw "Shortcut taskbar identity could not be saved: $shortcutPath"}
}
# Retire only verified shortcuts belonging to our two installed entry points.
# Keep each original link in this update's rollback folder rather than deleting it.
$RetiredLinks=@()
foreach ($directory in @($Desktop,$StartDir,$StartupDir)) {
    $oldLink=Join-Path $directory 'DeepSeek.lnk'
    if (-not (Test-Path -LiteralPath $oldLink -PathType Leaf)) { continue }
    $oldShortcut=$shell.CreateShortcut($oldLink)
    if ($oldShortcut.TargetPath -notin @($ExeDst,(Join-Path $env:LOCALAPPDATA 'Programs\DeepSeekFloat\DeepSeekFloat.exe'),(Join-Path $env:LOCALAPPDATA 'Programs\DeepSeekFloat\DeepSeek.exe'))) { continue }
    $backupName=if($directory -eq $Desktop){'desktop-DeepSeek.lnk'}elseif($directory -eq $StartDir){'start-DeepSeek.lnk'}else{'startup-DeepSeek.lnk'}
    Move-Item -LiteralPath $oldLink -Destination (Join-Path $RollbackDir $backupName)
    $RetiredLinks += $oldLink
}
# Notify only the application's changed resources and links; do not clear the
# machine-wide icon cache or restart Explorer to refresh one application.
if (-not ('ReflexShellRefresh' -as [type])) {
    Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class ReflexShellRefresh {
    [DllImport("shell32.dll",CharSet=CharSet.Unicode)]
    public static extern void SHChangeNotify(uint events,uint flags,string path,IntPtr unused);
}
'@
}
foreach ($retiredPath in $RetiredLinks) {
    [ReflexShellRefresh]::SHChangeNotify(0x4,0x1005,$retiredPath,[IntPtr]::Zero)
}
foreach ($changedPath in @($ExeDst,(Join-Path $InstallDir 'icon.ico'),$DesktopLnk,$StartLnk,$StartupLnk)) {
    if(Test-Path -LiteralPath $changedPath){[ReflexShellRefresh]::SHChangeNotify(0x2000,0x2005,$changedPath,[IntPtr]::Zero)}
}
# Keep the previous installation directory: it may contain unmanaged files.
# Upgrade only the managed files staged above, matching the NSIS policy.
if (-not $NoLaunch) { Start-Process -FilePath $ExeDst -WindowStyle Hidden }
Write-Output "installed: $ExeDst"
Write-Output "rollback files: $RollbackDir"
