param(
  [string]$ExePath = (Join-Path $env:LOCALAPPDATA "Programs\pocketAI\pocketAI.exe"),
  [switch]$UseRealConfig
)
$ErrorActionPreference = "Stop"
$env:LIB = ""
Add-Type -AssemblyName System.Drawing
$src = @'
using System; using System.Text; using System.Runtime.InteropServices;
public class K {
 delegate bool EP(IntPtr h, IntPtr l);
 [DllImport("user32.dll")] static extern bool EnumWindows(EP p, IntPtr l);
 [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
 [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
 [DllImport("user32.dll")] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
 [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
 public static IntPtr FindTitle(uint pid, string title) { IntPtr f = IntPtr.Zero;
  EnumWindows(delegate(IntPtr h, IntPtr l) { uint p; GetWindowThreadProcessId(h, out p);
   if (p == pid) { StringBuilder t = new StringBuilder(64); GetWindowText(h, t, 64); if (t.ToString() == title) { f = h; return false; } }
   return true; }, IntPtr.Zero); return f; }
 public static IntPtr FindMain(uint pid) { return FindTitle(pid, "pocketAI"); }
 public static void Combo(byte mod, byte key) {
  keybd_event(mod, 0, 0, UIntPtr.Zero); keybd_event(key, 0, 0, UIntPtr.Zero);
  keybd_event(key, 0, 2, UIntPtr.Zero); keybd_event(mod, 0, 2, UIntPtr.Zero); }
}
'@
Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition $src

$procName = [IO.Path]::GetFileNameWithoutExtension($ExePath)
Stop-Process -Name pocketAI, pocketai-v2 -Force -ErrorAction SilentlyContinue
Start-Sleep 1

$isoDir = Join-Path $env:TEMP ("pocketai-iso-tog-" + [Guid]::NewGuid().ToString("N").Substring(0, 8))
$origCfg = $null
if (-not $UseRealConfig) {
  New-Item -ItemType Directory -Force $isoDir | Out-Null
  $cfg = Join-Path $isoDir "settings.json"
  $json = @{ theme = "light"; hotkey = "Ctrl+Space"; capture_hotkey = "Ctrl+Shift+D"; client = "deepseek" } | ConvertTo-Json
  [IO.File]::WriteAllText($cfg, $json, (New-Object Text.UTF8Encoding($false)))
  $env:POCKETAI_CONFIG_DIR = $isoDir
} else {
  $cfg = "$env:APPDATA\cloud.doitbenai.pocketai\settings.json"
  $origCfg = Get-Content $cfg -Raw
  $j = $origCfg | ConvertFrom-Json
  $j.hotkey = "Ctrl+Space"
  [IO.File]::WriteAllText($cfg, ($j | ConvertTo-Json), (New-Object Text.UTF8Encoding($false)))
}

try {
  $proc = Start-Process $ExePath -PassThru
  Start-Sleep 8
  $h = [K]::FindMain([uint32]$proc.Id)
  $v0 = [K]::IsWindowVisible($h)
  "visible before: $v0"
  [K]::Combo(0x11, 0x20); Start-Sleep 1.2
  $v1 = [K]::IsWindowVisible($h)
  "visible after Ctrl+Space #1: $v1"
  [K]::Combo(0x11, 0x20); Start-Sleep 1.2
  $v2 = [K]::IsWindowVisible($h)
  "visible after Ctrl+Space #2: $v2"
  if ($v1 -and (-not $v2)) {
    # Started unfocused behind another window: #1 focused it, #2 hid it, #3 wakes it back.
    [K]::Combo(0x11, 0x20); Start-Sleep 1.2
    $v3 = [K]::IsWindowVisible($h)
    "visible after Ctrl+Space #3: $v3"
    if (-not $v3) { throw "Wake after hide failed: v0=$v0 v1=$v1 v2=$v2 v3=$v3" }
  } elseif (-not ($v0 -and (-not $v1) -and $v2)) {
    throw "Toggle assertion failed: before=$v0 after1=$v1 after2=$v2"
  }

  # Companion hide check: open settings while main is visible, press Ctrl+Space -> BOTH hide together.
  Start-Process $ExePath -ArgumentList "--settings"
  Start-Sleep 3
  $hs = [K]::FindTitle([uint32]$proc.Id, "pocketAI 设置")
  $svBefore = ($hs -ne [IntPtr]::Zero) -and [K]::IsWindowVisible($hs)
  "companion settings visible before Ctrl+Space: $svBefore"
  if (-not $svBefore) { throw "Settings window did not appear for companion-hide test" }
  [K]::Combo(0x11, 0x20); Start-Sleep 1.2
  $mvAfter = [K]::IsWindowVisible($h)
  $hsAfter = [K]::FindTitle([uint32]$proc.Id, "pocketAI 设置")
  $svAfter = ($hsAfter -ne [IntPtr]::Zero) -and [K]::IsWindowVisible($hsAfter)
  "companion hide after Ctrl+Space: main=$mvAfter settings=$svAfter"
  if ($mvAfter -or $svAfter) { throw "Companion hide failed: main=$mvAfter settings=$svAfter" }
} finally {
  Stop-Process -Name pocketAI, pocketai-v2, $procName -Force -ErrorAction SilentlyContinue
  Remove-Item Env:\POCKETAI_CONFIG_DIR -ErrorAction SilentlyContinue
  if ($UseRealConfig -and $null -ne $origCfg) {
    $origCfg | Set-Content -Encoding UTF8 $cfg
  }
  if (-not $UseRealConfig -and (Test-Path $isoDir)) {
    Remove-Item $isoDir -Recurse -Force -ErrorAction SilentlyContinue
  }
}
