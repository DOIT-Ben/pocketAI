param(
  [string]$ExePath = (Join-Path $env:LOCALAPPDATA "Programs\pocketAI\pocketAI.exe")
)
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force "$env:TEMP\pocketai-shots" | Out-Null
$env:LIB = ""
Add-Type -AssemblyName System.Drawing, System.Windows.Forms

$src = @'
using System;
using System.Text;
using System.Drawing;
using System.Threading;
using System.Runtime.InteropServices;

public class OrbTest {
  delegate bool EP(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] static extern bool EnumWindows(EP p, IntPtr l);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] static extern void mouse_event(uint dwFlags, int dx, int dy, uint dwData, UIntPtr extra);

  const uint MOUSEEVENTF_LEFTDOWN  = 0x0002;
  const uint MOUSEEVENTF_LEFTUP    = 0x0004;
  const uint MOUSEEVENTF_RIGHTDOWN = 0x0008;
  const uint MOUSEEVENTF_RIGHTUP   = 0x0010;

  public struct R { public int L, T, Rr, B; }

  public static IntPtr FindTitle(uint pid, string title) {
    IntPtr found = IntPtr.Zero;
    EnumWindows(delegate(IntPtr h, IntPtr l) {
      uint p;
      GetWindowThreadProcessId(h, out p);
      if (p == pid) {
        StringBuilder t = new StringBuilder(128);
        GetWindowText(h, t, 128);
        if (t.ToString() == title) {
          found = h;
          return false;
        }
      }
      return true;
    }, IntPtr.Zero);
    return found;
  }

  public static void ClickLeft(int x, int y) {
    SetCursorPos(x, y);
    Thread.Sleep(60);
    mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, UIntPtr.Zero);
    Thread.Sleep(45);
    mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, UIntPtr.Zero);
    Thread.Sleep(80);
  }

  public static void ClickRight(int x, int y) {
    SetCursorPos(x, y);
    Thread.Sleep(60);
    mouse_event(MOUSEEVENTF_RIGHTDOWN, 0, 0, 0, UIntPtr.Zero);
    Thread.Sleep(45);
    mouse_event(MOUSEEVENTF_RIGHTUP, 0, 0, 0, UIntPtr.Zero);
    Thread.Sleep(80);
  }

  public struct DragStats {
    public bool SetCursorOk;
    public int MaxOffsetErr;
    public int MaxStepAnomaly;
    public bool SnapBackMidDrag;
  }

  public static DragStats DragLeftTrace(IntPtr orb, int x1, int y1, int x2, int y2, int rightEdgeX) {
    var st = new DragStats { SetCursorOk = true };
    if (!SetCursorPos(x1, y1)) { st.SetCursorOk = false; return st; }
    Thread.Sleep(60);
    R r0; GetWindowRect(orb, out r0);
    int initOffX = x1 - r0.L;
    int initOffY = y1 - r0.T;
    mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, UIntPtr.Zero);
    Thread.Sleep(45);
    int steps = 22;
    int prevL = r0.L, prevT = r0.T, prevX = x1, prevY = y1;
    bool engaged = false;
    for (int i = 1; i <= steps; i++) {
      int x = x1 + (x2 - x1) * i / steps;
      int y = y1 + (y2 - y1) * i / steps;
      if (!SetCursorPos(x, y)) { st.SetCursorOk = false; break; }
      Thread.Sleep(18);
      R r; GetWindowRect(orb, out r);
      int dL = r.L - prevL, dT = r.T - prevT;
      int dX = x - prevX, dY = y - prevY;
      if (i >= 4) {
        if (!engaged && (r.L != r0.L || r.T != r0.T)) engaged = true;
        if (engaged) {
          int offErr = Math.Max(Math.Abs((x - r.L) - initOffX), Math.Abs((y - r.T) - initOffY));
          if (offErr > st.MaxOffsetErr) st.MaxOffsetErr = offErr;
          int anom = Math.Max(Math.Abs(dL - dX), Math.Abs(dT - dY));
          if (anom > st.MaxStepAnomaly) st.MaxStepAnomaly = anom;
          if (x < rightEdgeX - 240 && r.Rr >= rightEdgeX - 8) {
            st.SnapBackMidDrag = true;
          }
        }
      }
      prevL = r.L; prevT = r.T; prevX = x; prevY = y;
    }
    Thread.Sleep(50);
    mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, UIntPtr.Zero);
    Thread.Sleep(120);
    return st;
  }

  public static void CaptureRegion(int x, int y, int w, int h, string path) {
    if (w < 10) w = 10;
    if (h < 10) h = 10;
    using (Bitmap b = new Bitmap(w, h)) {
      using (Graphics g = Graphics.FromImage(b)) {
        g.CopyFromScreen(x, y, 0, 0, new Size(w, h));
      }
      b.Save(path);
    }
  }
}
'@
Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition $src
[void][OrbTest]::SetProcessDPIAware()

$shotsDir = "$env:TEMP\pocketai-shots"
$procName = [IO.Path]::GetFileNameWithoutExtension($ExePath)
Stop-Process -Name pocketAI, pocketai-v2 -Force -ErrorAction SilentlyContinue
Start-Sleep 1

$isoDir = Join-Path $env:TEMP ("pocketai-iso-orb-" + [Guid]::NewGuid().ToString("N").Substring(0, 8))
New-Item -ItemType Directory -Force $isoDir | Out-Null
$cfg = Join-Path $isoDir "settings.json"
$json = @{
  theme = "light"
  hotkey = "Ctrl+Space"
  capture_hotkey = "Ctrl+Shift+D"
  client = "deepseek"
  floating_orb_enabled = $true
  floating_orb_side = "right"
  floating_orb_y_ratio = 0.62
} | ConvertTo-Json
[IO.File]::WriteAllText($cfg, $json, (New-Object Text.UTF8Encoding($false)))
$env:POCKETAI_CONFIG_DIR = $isoDir

try {
  $wa = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
  # Park cursor safely in center before launch so orb starts docked
  [void][OrbTest]::SetCursorPos([int]($wa.Left + $wa.Width / 2), [int]($wa.Top + $wa.Height / 2))

  $proc = Start-Process $ExePath -ArgumentList "--background" -PassThru
  $orb = [IntPtr]::Zero
  for ($i = 0; $i -lt 40; $i++) {
    Start-Sleep -Milliseconds 150
    $cand = [OrbTest]::FindTitle([uint32]$proc.Id, "pocketAI 悬浮球")
    if ($cand -ne [IntPtr]::Zero -and [OrbTest]::IsWindowVisible($cand)) {
      $orb = $cand
      break
    }
  }
  if ($orb -eq [IntPtr]::Zero) { throw "Floating orb window did not appear" }
  Start-Sleep -Milliseconds 500

  # Test 1: Docked slim edge state flush at right edge
  $rDock = New-Object OrbTest+R
  [void][OrbTest]::GetWindowRect($orb, [ref]$rDock)
  $dockW = $rDock.Rr - $rDock.L
  "Test 1 (docked slim edge): rect=($($rDock.L),$($rDock.T),$($rDock.Rr),$($rDock.B)) w=$dockW workRight=$($wa.Right)"
  if ($dockW -gt 64) { throw "Expected slim docked orb (w<=64), got w=$dockW" }
  if ([Math]::Abs($rDock.Rr - $wa.Right) -gt 6) { throw "Docked orb not flush with right edge: R=$($rDock.Rr) workRight=$($wa.Right)" }
  [OrbTest]::CaptureRegion([Math]::Max(0, $rDock.L - 80), [Math]::Max(0, $rDock.T - 20), $dockW + 80, ($rDock.B - $rDock.T) + 40, "$shotsDir\orb-docked.png")

  # Test 2: Hover over docked strip -> expands to full circular orb
  $hx = $rDock.L + [int][Math]::Round($dockW * 0.5)
  $hy = $rDock.T + [int][Math]::Round(($rDock.B - $rDock.T) * 0.5)
  [void][OrbTest]::SetCursorPos($hx, $hy)
  $expanded = $false
  $rExp = New-Object OrbTest+R
  for ($i = 0; $i -lt 20; $i++) {
    Start-Sleep -Milliseconds 100
    [void][OrbTest]::GetWindowRect($orb, [ref]$rExp)
    if (($rExp.Rr - $rExp.L) -ge 60) {
      $expanded = $true
      break
    }
  }
  $expW = $rExp.Rr - $rExp.L
  "Test 2 (hover -> expanded orb): expanded=$expanded rect=($($rExp.L),$($rExp.T),$($rExp.Rr),$($rExp.B)) w=$expW"
  if (-not $expanded) { throw "Orb did not expand on hover (w=$expW)" }
  Start-Sleep -Milliseconds 250
  [OrbTest]::CaptureRegion([Math]::Max(0, $rExp.L - 30), [Math]::Max(0, $rExp.T - 20), $expW + 30, ($rExp.B - $rExp.T) + 40, "$shotsDir\orb-expanded.png")

  # Test 3: Left-click toggles main window open -> click again toggles main window hidden
  $cx = $rExp.L + [int][Math]::Round($expW * 0.5)
  $cy = $rExp.T + [int][Math]::Round(($rExp.B - $rExp.T) * 0.5)
  $mainHwnd = [OrbTest]::FindTitle([uint32]$proc.Id, "pocketAI")
  [OrbTest]::ClickLeft($cx, $cy)
  $mainShown = $false
  for ($i = 0; $i -lt 20; $i++) {
    Start-Sleep -Milliseconds 100
    if ($mainHwnd -eq [IntPtr]::Zero) { $mainHwnd = [OrbTest]::FindTitle([uint32]$proc.Id, "pocketAI") }
    if ($mainHwnd -ne [IntPtr]::Zero -and [OrbTest]::IsWindowVisible($mainHwnd)) {
      $mainShown = $true
      break
    }
  }
  "Test 3a (left-click -> show main): visible=$mainShown"
  if (-not $mainShown) { throw "Clicking orb did not show pocketAI main window" }

  Start-Sleep -Milliseconds 250
  [OrbTest]::ClickLeft($cx, $cy)
  $mainHidden = $false
  for ($i = 0; $i -lt 20; $i++) {
    Start-Sleep -Milliseconds 100
    if (-not [OrbTest]::IsWindowVisible($mainHwnd)) {
      $mainHidden = $true
      break
    }
  }
  "Test 3b (left-click again -> hide main): hidden=$mainHidden"
  if (-not $mainHidden) { throw "Second click on orb did not hide pocketAI main window" }

  # Test 4: Right-click opens context menu -> capture screenshot -> click outside dismisses
  [OrbTest]::ClickRight($cx, $cy)
  $menuOpen = $false
  $rMenu = New-Object OrbTest+R
  for ($i = 0; $i -lt 20; $i++) {
    Start-Sleep -Milliseconds 100
    [void][OrbTest]::GetWindowRect($orb, [ref]$rMenu)
    if (($rMenu.Rr - $rMenu.L) -ge 180) {
      $menuOpen = $true
      break
    }
  }
  $menuW = $rMenu.Rr - $rMenu.L
  "Test 4 (right-click -> context menu): open=$menuOpen rect=($($rMenu.L),$($rMenu.T),$($rMenu.Rr),$($rMenu.B)) w=$menuW"
  if (-not $menuOpen) { throw "Orb right-click context menu did not open (w=$menuW)" }
  Start-Sleep -Milliseconds 250
  [OrbTest]::CaptureRegion([Math]::Max(0, $rMenu.L - 16), [Math]::Max(0, $rMenu.T - 16), $menuW + 16, ($rMenu.B - $rMenu.T) + 32, "$shotsDir\orb-menu.png")

  # Dismiss menu by clicking outside to its left
  [OrbTest]::ClickLeft([Math]::Max($wa.Left + 50, $rMenu.L - 60), $cy)
  Start-Sleep -Milliseconds 350

  # Re-hover orb to ensure expanded, then Test 5: Drag orb to screen center -> stays free-floating
  [void][OrbTest]::SetCursorPos($cx, $cy)
  Start-Sleep -Milliseconds 250
  $rPreDrag = New-Object OrbTest+R
  [void][OrbTest]::GetWindowRect($orb, [ref]$rPreDrag)
  $dragStartX = $rPreDrag.L + [int][Math]::Round(($rPreDrag.Rr - $rPreDrag.L) * 0.5)
  $dragStartY = $rPreDrag.T + [int][Math]::Round(($rPreDrag.B - $rPreDrag.T) * 0.5)
  $centerX = $wa.Left + [int]($wa.Width * 0.5)
  $centerY = $wa.Top + [int]($wa.Height * 0.45)
  $dragStats = [OrbTest]::DragLeftTrace($orb, $dragStartX, $dragStartY, $centerX, $centerY, $wa.Right)
  if (-not $dragStats.SetCursorOk) { throw "SetCursorPos failed during orb drag test (UIPI / elevated foreground window?)" }
  "Test 5a (drag to center trajectory): maxOffsetErr=$($dragStats.MaxOffsetErr)px maxStepAnomaly=$($dragStats.MaxStepAnomaly)px snapBackMidDrag=$($dragStats.SnapBackMidDrag)"
  if ($dragStats.SnapBackMidDrag) { throw "Orb snapped back to right edge mid-drag!" }
  if ($dragStats.MaxOffsetErr -gt 45) { throw "Orb detached from cursor during drag (maxOffsetErr=$($dragStats.MaxOffsetErr)px > 45px)" }

  # Park cursor away and wait past dock delay (1900ms): orb must stay free-floating in center & full width
  [void][OrbTest]::SetCursorPos($wa.Left + 120, $wa.Top + 120)
  Start-Sleep -Milliseconds 1900
  $rFloat = New-Object OrbTest+R
  [void][OrbTest]::GetWindowRect($orb, [ref]$rFloat)
  $floatW = $rFloat.Rr - $rFloat.L
  $floatCx = $rFloat.L + [int]($floatW / 2)
  "Test 5b (free-float center hold): rect=($($rFloat.L),$($rFloat.T),$($rFloat.Rr),$($rFloat.B)) w=$floatW centerX=$floatCx targetX=$centerX"
  if ([Math]::Abs($floatCx - $centerX) -gt 45) { throw "Free-floating orb did not stay at center (centerX=$floatCx, targetX=$centerX)" }
  if ($floatW -lt 60) { throw "Free-floating orb unexpectedly shrank to ear-tab (w=$floatW)" }

  # Test 6: Drag orb from center to near left edge -> snaps flush to left edge & docks when idle
  $floatCy = $rFloat.T + [int](($rFloat.B - $rFloat.T) / 2)
  $nearLeftX = $wa.Left + 24
  $nearLeftY = $wa.Top + [int]($wa.Height * 0.50)
  $dragLeftStats = [OrbTest]::DragLeftTrace($orb, $floatCx, $floatCy, $nearLeftX, $nearLeftY, $wa.Right)
  if (-not $dragLeftStats.SetCursorOk) { throw "SetCursorPos failed during left-edge drag test" }
  "Test 6a (drag to left edge trajectory): maxOffsetErr=$($dragLeftStats.MaxOffsetErr)px maxStepAnomaly=$($dragLeftStats.MaxStepAnomaly)px"
  if ($dragLeftStats.MaxOffsetErr -gt 45) { throw "Orb detached during left-edge drag (maxOffsetErr=$($dragLeftStats.MaxOffsetErr)px > 45px)" }

  $snappedLeft = $false
  $rLeft = New-Object OrbTest+R
  for ($i = 0; $i -lt 25; $i++) {
    Start-Sleep -Milliseconds 100
    [void][OrbTest]::GetWindowRect($orb, [ref]$rLeft)
    if ($rLeft.L -le ($wa.Left + 6)) {
      $snappedLeft = $true
      break
    }
  }
  "Test 6b (near left edge -> snap left edge): snappedLeft=$snappedLeft rect=($($rLeft.L),$($rLeft.T),$($rLeft.Rr),$($rLeft.B)) workLeft=$($wa.Left)"
  if (-not $snappedLeft) { throw "Orb did not snap to left edge after drag near edge (L=$($rLeft.L), workLeft=$($wa.Left))" }

  # Park cursor away and verify idle collapse into slim left ear-tab
  [void][OrbTest]::SetCursorPos($wa.Left + 500, $wa.Top + 500)
  Start-Sleep -Milliseconds 1950
  $rLeftDock = New-Object OrbTest+R
  [void][OrbTest]::GetWindowRect($orb, [ref]$rLeftDock)
  $leftDockW = $rLeftDock.Rr - $rLeftDock.L
  "Test 6c (left edge idle -> slim ear-tab): rect=($($rLeftDock.L),$($rLeftDock.T),$($rLeftDock.Rr),$($rLeftDock.B)) w=$leftDockW"
  if ($leftDockW -gt 64 -or $rLeftDock.L -gt ($wa.Left + 6)) {
    throw "Left-docked orb did not collapse cleanly to slim ear-tab (w=$leftDockW, L=$($rLeftDock.L))"
  }

  "ALL FLOATING ORB E2E CHECKS PASSED"
} finally {
  Stop-Process -Name pocketAI, pocketai-v2, $procName -Force -ErrorAction SilentlyContinue
  Remove-Item Env:\POCKETAI_CONFIG_DIR -ErrorAction SilentlyContinue
  if (Test-Path $isoDir) {
    Remove-Item $isoDir -Recurse -Force -ErrorAction SilentlyContinue
  }
}
