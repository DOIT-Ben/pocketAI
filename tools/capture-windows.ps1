param(
  [string]$Theme = "system",
  [string]$Tag = "light",
  [string]$ExePath = (Join-Path $env:LOCALAPPDATA "Programs\pocketAI\pocketAI.exe"),
  [switch]$UseRealConfig
)
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force "$env:TEMP\pocketai-shots" | Out-Null
$env:LIB = ""
Add-Type -AssemblyName System.Drawing
$src = @'
using System; using System.Text; using System.Drawing; using System.Runtime.InteropServices;
public class P {
 delegate bool EP(IntPtr h, IntPtr l);
 [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
 [DllImport("user32.dll")] static extern bool EnumWindows(EP p, IntPtr l);
 [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
 [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
 [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out R r);
 [DllImport("user32.dll")] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
 [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
 public struct R { public int L,T,Rr,B; }
 public static IntPtr FindTitle(uint pid, string title) {
  IntPtr f = IntPtr.Zero;
  EnumWindows(delegate(IntPtr h, IntPtr l) {
   uint p; GetWindowThreadProcessId(h, out p);
   if (p == pid && IsWindowVisible(h)) {
    StringBuilder t = new StringBuilder(128); GetWindowText(h, t, 128);
    if (t.ToString() == title) { f = h; return false; }
   }
   return true;
  }, IntPtr.Zero);
  return f;
 }
 public static void Save(IntPtr h, string path) {
  R r; GetWindowRect(h, out r); int w = r.Rr - r.L, hh = r.B - r.T;
  using (Bitmap b = new Bitmap(w, hh)) {
   using (Graphics g = Graphics.FromImage(b)) { IntPtr dc = g.GetHdc(); PrintWindow(h, dc, 2); g.ReleaseHdc(dc); }
   b.Save(path);
  }
 }
}
'@
Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition $src
[void][P]::SetProcessDPIAware()

$s = "$env:TEMP\pocketai-shots"
$procName = [IO.Path]::GetFileNameWithoutExtension($ExePath)
Stop-Process -Name pocketAI, pocketai-v2 -Force -ErrorAction SilentlyContinue
Start-Sleep 1

$isoDir = Join-Path $env:TEMP ("pocketai-iso-cap-" + [Guid]::NewGuid().ToString("N").Substring(0, 8))
$origCfg = $null
if (-not $UseRealConfig) {
  New-Item -ItemType Directory -Force $isoDir | Out-Null
  $cfg = Join-Path $isoDir "settings.json"
  $json = @{ theme = $Theme; hotkey = "Ctrl+Space"; capture_hotkey = "Ctrl+Shift+D"; client = "deepseek" } | ConvertTo-Json
  [IO.File]::WriteAllText($cfg, $json, (New-Object Text.UTF8Encoding($false)))
  $env:POCKETAI_CONFIG_DIR = $isoDir
} else {
  $cfg = "$env:APPDATA\cloud.doitbenai.pocketai\settings.json"
  $origCfg = Get-Content $cfg -Raw
  $j = $origCfg | ConvertFrom-Json
  $j.theme = $Theme
  [IO.File]::WriteAllText($cfg, ($j | ConvertTo-Json), (New-Object Text.UTF8Encoding($false)))
}

try {
  $proc = Start-Process $ExePath -PassThru
  Start-Sleep 8
  $h = [P]::FindTitle([uint32]$proc.Id, "pocketAI")
  "main hwnd $h"
  if ($h -ne [IntPtr]::Zero) { [P]::Save($h, "$s\main-$Tag.png") }

  Start-Process $ExePath -ArgumentList "--settings"
  Start-Sleep 3
  $h2 = [P]::FindTitle([uint32]$proc.Id, "pocketAI 设置")
  "settings hwnd $h2"
  if ($h2 -ne [IntPtr]::Zero) { [P]::Save($h2, "$s\settings-$Tag.png") }

  Start-Process $ExePath -ArgumentList "--settings-about"
  Start-Sleep 2
  $h2b = [P]::FindTitle([uint32]$proc.Id, "pocketAI 设置")
  "about hwnd $h2b"
  if ($h2b -ne [IntPtr]::Zero) { [P]::Save($h2b, "$s\about-$Tag.png") }

  Start-Process $ExePath -ArgumentList "--feedback"
  Start-Sleep 3
  $h3 = [P]::FindTitle([uint32]$proc.Id, "pocketAI 反馈")
  "feedback hwnd $h3"
  if ($h3 -ne [IntPtr]::Zero) { [P]::Save($h3, "$s\feedback-$Tag.png") }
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
