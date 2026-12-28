param(
  [string]$ExePath = (Join-Path $env:LOCALAPPDATA "Programs\pocketAI\pocketAI.exe"),
  [switch]$UseRealConfig
)
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force "$env:TEMP\pocketai-shots" | Out-Null
$env:LIB = ""
Add-Type -AssemblyName System.Drawing
$src = @'
using System; using System.Text; using System.Drawing; using System.Runtime.InteropServices;
public class K {
 delegate bool EP(IntPtr h, IntPtr l);
 [DllImport("user32.dll")] static extern bool EnumWindows(EP p, IntPtr l);
 [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
 [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
 [DllImport("user32.dll")] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
 [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out R r);
 [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr h, out R r);
 [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr h, ref PT pt);
 [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
 [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
 [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr ctx);
 [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
 [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int cx, int cy, uint flags);
 [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
 [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
 [DllImport("user32.dll")] public static extern void mouse_event(uint f, int dx, int dy, uint d, UIntPtr e);
 [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
 public struct R { public int L,T,Rr,B; }
 public struct PT { public int X,Y; }
 public static void EnablePerMonitorDpi() {
  try { if (!SetProcessDpiAwarenessContext(new IntPtr(-4))) SetProcessDPIAware(); }
  catch { SetProcessDPIAware(); }
 }
 public static IntPtr FindSettings(uint pid) { IntPtr f = IntPtr.Zero;
  EnumWindows(delegate(IntPtr h, IntPtr l) { uint p; GetWindowThreadProcessId(h, out p);
   if (p == pid && IsWindowVisible(h)) { StringBuilder t = new StringBuilder(64); GetWindowText(h, t, 64); if (t.ToString() == "pocketAI 设置") { f = h; return false; } }
   return true; }, IntPtr.Zero); return f; }
 public static int[] ClientRectScreen(IntPtr h) {
  R r; GetClientRect(h, out r);
  PT pt = new PT { X = 0, Y = 0 }; ClientToScreen(h, ref pt);
  return new int[]{ pt.X, pt.Y, r.Rr - r.L, r.B - r.T };
 }
 public static void Click(int x, int y) { SetCursorPos(x, y); System.Threading.Thread.Sleep(60); mouse_event(2,0,0,0,UIntPtr.Zero); System.Threading.Thread.Sleep(40); mouse_event(4,0,0,0,UIntPtr.Zero); }
 public static void Key(byte vk) { keybd_event(vk, 0, 0, UIntPtr.Zero); System.Threading.Thread.Sleep(30); keybd_event(vk, 0, 2, UIntPtr.Zero); }
 public static void Combo2(byte mod, byte key) {
  keybd_event(mod, 0, 0, UIntPtr.Zero); System.Threading.Thread.Sleep(30);
  keybd_event(key, 0, 0, UIntPtr.Zero); System.Threading.Thread.Sleep(30);
  keybd_event(key, 0, 2, UIntPtr.Zero); System.Threading.Thread.Sleep(30);
  keybd_event(mod, 0, 2, UIntPtr.Zero); }
 public static void Combo3(byte mod1, byte mod2, byte key) {
  keybd_event(mod1, 0, 0, UIntPtr.Zero); System.Threading.Thread.Sleep(25);
  keybd_event(mod2, 0, 0, UIntPtr.Zero); System.Threading.Thread.Sleep(25);
  keybd_event(key, 0, 0, UIntPtr.Zero); System.Threading.Thread.Sleep(25);
  keybd_event(key, 0, 2, UIntPtr.Zero); System.Threading.Thread.Sleep(25);
  keybd_event(mod2, 0, 2, UIntPtr.Zero); System.Threading.Thread.Sleep(25);
  keybd_event(mod1, 0, 2, UIntPtr.Zero); }
}
'@
Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition $src
[K]::EnablePerMonitorDpi()

$procName = [IO.Path]::GetFileNameWithoutExtension($ExePath)
Stop-Process -Name pocketAI, pocketai-v2 -Force -ErrorAction SilentlyContinue
Start-Sleep 1

$isoDir = Join-Path $env:TEMP ("pocketai-iso-rec-" + [Guid]::NewGuid().ToString("N").Substring(0, 8))
$origCfg = $null
if (-not $UseRealConfig) {
  New-Item -ItemType Directory -Force $isoDir | Out-Null
  $cfg = Join-Path $isoDir "settings.json"
  $json = @{ theme = "light"; hotkey = "Ctrl+Shift+Space"; capture_hotkey = "Ctrl+Shift+D"; client = "deepseek" } | ConvertTo-Json
  [IO.File]::WriteAllText($cfg, $json, (New-Object Text.UTF8Encoding($false)))
  $env:POCKETAI_CONFIG_DIR = $isoDir
} else {
  $cfg = "$env:APPDATA\cloud.doitbenai.pocketai\settings.json"
  $origCfg = Get-Content $cfg -Raw
}

$env:POCKETAI_HOOK_LOG = "1"
Remove-Item "$env:TEMP\pocketai-hook.log" -ErrorAction SilentlyContinue

try {
  $proc = Start-Process $ExePath -ArgumentList "--settings" -PassThru
  $h = [IntPtr]::Zero
  for ($i = 0; $i -lt 30; $i++) {
    Start-Sleep -Milliseconds 500
    $h = [K]::FindSettings([uint32]$proc.Id)
    if ($h -ne [IntPtr]::Zero) { break }
  }
  "settings hwnd $h (exited=$($proc.HasExited))"
  if ($h -eq [IntPtr]::Zero) { throw "Settings window did not appear" }
  Start-Sleep -Milliseconds 1600
  [void][K]::SetWindowPos($h, [IntPtr](-1), 0, 0, 0, 0, 3)
  [void][K]::SetForegroundWindow($h)
  Start-Sleep -Milliseconds 250
  $c = [K]::ClientRectScreen($h)
  "client rect: $($c -join ','), fg=$([K]::GetForegroundWindow())"
  $btnX = $c[0] + [int][Math]::Round($c[2] * 0.80)
  $btnY = $c[1] + [int][Math]::Round($c[3] * 0.55)
  $blankX = $c[0] + [int][Math]::Round($c[2] * 0.25)
  $blankY = $c[1] + [int][Math]::Round($c[3] * 0.11)

  # Case 1: Record -> Esc cancels and preserves original hotkey
  [K]::Click($btnX, $btnY); Start-Sleep -Milliseconds 420
  [K]::Key(0x1B); Start-Sleep -Milliseconds 420
  $k1 = (Get-Content $cfg -Raw | ConvertFrom-Json).hotkey
  "case1 (Esc cancel) hotkey: $k1, fg=$([K]::GetForegroundWindow())"
  if ($k1 -ne "Ctrl+Shift+Space") { throw "Case 1 failed: expected Ctrl+Shift+Space, got $k1" }

  # Case 2: Record -> Click blank area cancels immediately
  [K]::Click($btnX, $btnY); Start-Sleep -Milliseconds 420
  [K]::Click($blankX, $blankY); Start-Sleep -Milliseconds 420
  $k2 = (Get-Content $cfg -Raw | ConvertFrom-Json).hotkey
  "case2 (blank-click cancel) hotkey: $k2, fg=$([K]::GetForegroundWindow())"
  if ($k2 -ne "Ctrl+Shift+Space") { throw "Case 2 failed: expected Ctrl+Shift+Space, got $k2" }

  # Case 3: Record -> Ctrl+Space captures and persists
  [K]::Click($btnX, $btnY); Start-Sleep -Milliseconds 450
  [K]::Combo2(0x11, 0x20); Start-Sleep -Milliseconds 650
  $k3 = (Get-Content $cfg -Raw | ConvertFrom-Json).hotkey
  "case3 (Ctrl+Space record) hotkey: $k3, fg=$([K]::GetForegroundWindow())"
  if ($k3 -ne "Ctrl+Space") { throw "Case 3 failed: expected Ctrl+Space, got $k3" }

  # Case 4: Re-record Ctrl+Space while Ctrl+Space is ALREADY bound (tests temp hotkey unregister/re-register)
  [K]::Click($btnX, $btnY); Start-Sleep -Milliseconds 450
  [K]::Combo2(0x11, 0x20); Start-Sleep -Milliseconds 650
  $k4 = (Get-Content $cfg -Raw | ConvertFrom-Json).hotkey
  "case4 (re-record Ctrl+Space) hotkey: $k4, fg=$([K]::GetForegroundWindow())"
  if ($k4 -ne "Ctrl+Space") { throw "Case 4 failed: expected Ctrl+Space, got $k4" }

  # Case 5: Immediate consecutive recording -> Ctrl+Alt+K
  [K]::Click($btnX, $btnY); Start-Sleep -Milliseconds 450
  [K]::Combo3(0x11, 0x12, 0x4B); Start-Sleep -Milliseconds 650
  $k5 = (Get-Content $cfg -Raw | ConvertFrom-Json).hotkey
  "case5 (consecutive Ctrl+Alt+K record) hotkey: $k5, fg=$([K]::GetForegroundWindow())"
  if ($k5 -ne "Ctrl+Alt+K") { throw "Case 5 failed: expected Ctrl+Alt+K, got $k5" }

  # Case 6: Immediately switch BACK to Ctrl+Space from Ctrl+Alt+K
  [K]::Click($btnX, $btnY); Start-Sleep -Milliseconds 450
  [K]::Combo2(0x11, 0x20); Start-Sleep -Milliseconds 650
  $k6 = (Get-Content $cfg -Raw | ConvertFrom-Json).hotkey
  "case6 (back to Ctrl+Space) hotkey: $k6, fg=$([K]::GetForegroundWindow())"
  if ($k6 -ne "Ctrl+Space") { throw "Case 6 failed: expected Ctrl+Space, got $k6" }
} finally {
  Stop-Process -Name pocketAI, pocketai-v2, $procName -Force -ErrorAction SilentlyContinue
  Remove-Item Env:\POCKETAI_CONFIG_DIR -ErrorAction SilentlyContinue
  Remove-Item Env:\POCKETAI_HOOK_LOG -ErrorAction SilentlyContinue
  if ($UseRealConfig -and $null -ne $origCfg) {
    [IO.File]::WriteAllText($cfg, $origCfg, (New-Object Text.UTF8Encoding($false)))
  }
  if (-not $UseRealConfig -and (Test-Path $isoDir)) {
    Remove-Item $isoDir -Recurse -Force -ErrorAction SilentlyContinue
  }
  "--- hook log"
  Get-Content "$env:TEMP\pocketai-hook.log" -ErrorAction SilentlyContinue
}
