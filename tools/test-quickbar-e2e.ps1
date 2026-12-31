param(
  [string]$ExePath = (Join-Path $env:LOCALAPPDATA "Programs\pocketAI\pocketAI.exe"),
  [switch]$UseRealConfig,
  [int]$AnswerWaitSec = 10
)
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force "$env:TEMP\pocketai-shots" | Out-Null
$env:LIB = ""
Add-Type -AssemblyName System.Drawing, System.Windows.Forms, WindowsBase, UIAutomationClient, UIAutomationTypes

$src = @'
using System;
using System.Text;
using System.Drawing;
using System.Threading;
using System.Runtime.InteropServices;

public class QbTest {
  delegate bool EP(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] static extern bool EnumWindows(EP p, IntPtr l);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int cx, int cy, uint flags);
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int hh, bool repaint);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] static extern void mouse_event(uint dwFlags, int dx, int dy, uint dwData, UIntPtr extra);

  const uint MOUSEEVENTF_LEFTDOWN = 0x0002;
  const uint MOUSEEVENTF_LEFTUP   = 0x0004;
  public const uint WM_CLOSE      = 0x0010;

  public struct R { public int L, T, Rr, B; }

  public static string TitleOf(IntPtr h) {
    if (h == IntPtr.Zero) return "";
    StringBuilder t = new StringBuilder(256);
    GetWindowText(h, t, 256);
    return t.ToString();
  }

  public static void BringFront(IntPtr h, int x, int y, int w, int hh) {
    ShowWindow(h, 9); // SW_RESTORE
    SetWindowPos(h, new IntPtr(-1), x, y, w, hh, 0x0040); // HWND_TOPMOST | SWP_SHOWWINDOW
    Thread.Sleep(60);
    Click(x + 60, y + Math.Min(250, hh - 40));
    Thread.Sleep(60);
    SetWindowPos(h, new IntPtr(-2), x, y, w, hh, 0x0040); // HWND_NOTOPMOST | SWP_SHOWWINDOW
    SetForegroundWindow(h);
  }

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

  public static IntPtr FindTitleContains(string needle) {
    IntPtr found = IntPtr.Zero;
    EnumWindows(delegate(IntPtr h, IntPtr l) {
      if (IsWindowVisible(h)) {
        StringBuilder t = new StringBuilder(256);
        GetWindowText(h, t, 256);
        if (t.ToString().IndexOf(needle, StringComparison.OrdinalIgnoreCase) >= 0) {
          found = h;
          return false;
        }
      }
      return true;
    }, IntPtr.Zero);
    return found;
  }

  public static void Drag(int x1, int y1, int x2, int y2) {
    SetCursorPos(x1, y1);
    Thread.Sleep(60);
    mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, UIntPtr.Zero);
    Thread.Sleep(50);
    int steps = 12;
    for (int i = 1; i <= steps; i++) {
      int x = x1 + (x2 - x1) * i / steps;
      int y = y1 + (y2 - y1) * i / steps;
      SetCursorPos(x, y);
      Thread.Sleep(18);
    }
    mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, UIntPtr.Zero);
    Thread.Sleep(60);
  }

  public static void Click(int x, int y) {
    SetCursorPos(x, y);
    Thread.Sleep(60);
    mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, UIntPtr.Zero);
    Thread.Sleep(40);
    mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, UIntPtr.Zero);
    Thread.Sleep(60);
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
[void][QbTest]::SetProcessDPIAware()

$shotsDir = "$env:TEMP\pocketai-shots"
$docPath = Join-Path $env:TEMP ("pocketai-e2e-doc-" + [Guid]::NewGuid().ToString("N").Substring(0, 8) + ".txt")
$docContent = @"
Large language models use self-attention to weigh token relationships across context.
Large language models use self-attention to weigh token relationships across context.
Large language models use self-attention to weigh token relationships across context.
Large language models use self-attention to weigh token relationships across context.
Large language models use self-attention to weigh token relationships across context.
Large language models use self-attention to weigh token relationships across context.
"@
[IO.File]::WriteAllText($docPath, $docContent, (New-Object Text.UTF8Encoding($false)))

$procName = [IO.Path]::GetFileNameWithoutExtension($ExePath)
Stop-Process -Name pocketAI, pocketai-v2 -Force -ErrorAction SilentlyContinue
Start-Sleep 1

$isoDir = Join-Path $env:TEMP ("pocketai-iso-qb-" + [Guid]::NewGuid().ToString("N").Substring(0, 8))
if (-not $UseRealConfig) {
  New-Item -ItemType Directory -Force $isoDir | Out-Null
  $cfg = Join-Path $isoDir "settings.json"
  $json = @{
    theme = "light"
    hotkey = "Ctrl+Space"
    capture_hotkey = "Ctrl+Shift+D"
    client = "deepseek"
    selection_popup_enabled = $true
    selection_popup_mode = "auto"
  } | ConvertTo-Json
  [IO.File]::WriteAllText($cfg, $json, (New-Object Text.UTF8Encoding($false)))
  $env:POCKETAI_CONFIG_DIR = $isoDir
}

$npHwnd = [IntPtr]::Zero
$proc = $null
try {
  $proc = Start-Process $ExePath -ArgumentList "--background" -PassThru
  Start-Sleep 5

  $docBase = [IO.Path]::GetFileNameWithoutExtension($docPath)
  Start-Process "notepad.exe" -ArgumentList "`"$docPath`""
  for ($i = 0; $i -lt 30; $i++) {
    Start-Sleep -Milliseconds 200
    $cand = [QbTest]::FindTitleContains($docBase)
    if ($cand -ne [IntPtr]::Zero) {
      $npHwnd = $cand
      break
    }
  }
  if ($npHwnd -eq [IntPtr]::Zero) { throw "Notepad window did not open for $docBase" }

  [QbTest]::BringFront($npHwnd, 220, 320, 920, 480)
  Start-Sleep -Milliseconds 600
  $qbPre = [QbTest]::FindTitle([uint32]$proc.Id, "pocketAI 划词")
  "Pre-warmed quickbar hwnd=$qbPre notepadHwnd=$npHwnd fgTitle='$([QbTest]::TitleOf([QbTest]::GetForegroundWindow()))'"

  # Test A1: Dragging empty window titlebar must NOT trigger quickbar.
  $nr = New-Object QbTest+R
  [void][QbTest]::GetWindowRect($npHwnd, [ref]$nr)
  [QbTest]::Drag($nr.L + 640, $nr.T + 20, $nr.L + 720, $nr.T + 20)
  Start-Sleep -Milliseconds 700
  $qbA1 = [QbTest]::FindTitle([uint32]$proc.Id, "pocketAI 划词")
  $visA1 = ($qbA1 -ne [IntPtr]::Zero) -and [QbTest]::IsWindowVisible($qbA1)
  "Test A1 (titlebar drag must not show quickbar): visible=$visA1"
  if ($visA1) { throw "False positive: quickbar appeared after window titlebar drag" }

  # Test A2: Dragging across tab strip must NOT trigger quickbar.
  [QbTest]::BringFront($npHwnd, 220, 340, 920, 480)
  Start-Sleep -Milliseconds 400
  [void][QbTest]::GetWindowRect($npHwnd, [ref]$nr)
  [QbTest]::Drag($nr.L + 160, $nr.T + 22, $nr.L + 260, $nr.T + 22)
  Start-Sleep -Milliseconds 700
  $qbA2 = [QbTest]::FindTitle([uint32]$proc.Id, "pocketAI 划词")
  $visA2 = ($qbA2 -ne [IntPtr]::Zero) -and [QbTest]::IsWindowVisible($qbA2)
  "Test A2 (tab strip drag must not show quickbar): visible=$visA2"
  if ($visA2) { throw "False positive: quickbar appeared after tab strip drag" }

  # Re-anchor Notepad lower on screen (Y=660) so BOTH pill and 380-468px Answer Card sit cleanly ABOVE selection.
  [QbTest]::BringFront($npHwnd, 260, 660, 920, 460)
  Start-Sleep -Milliseconds 500
  [void][QbTest]::GetWindowRect($npHwnd, [ref]$nr)
  # Click once inside Notepad edit area to guarantee focus inside Notepad.
  [QbTest]::Click($nr.L + 60, $nr.T + 250)
  Start-Sleep -Milliseconds 250

  # Pre-condition: put a bitmap image onto the Windows clipboard (simulates PixPin / WeChat screenshot).
  # Our upgraded binary clipboard backup must still trigger quickbar AND restore the image afterward.
  $testBmp = New-Object System.Drawing.Bitmap(16, 16)
  $bmpG = [System.Drawing.Graphics]::FromImage($testBmp)
  $bmpG.Clear([System.Drawing.Color]::CornflowerBlue)
  $bmpG.Dispose()
  [System.Windows.Forms.Clipboard]::SetImage($testBmp)
  $testBmp.Dispose()
  Start-Sleep -Milliseconds 100
  $hadImgBefore = [System.Windows.Forms.Clipboard]::ContainsImage()
  "Clipboard image pre-condition: ContainsImage=$hadImgBefore"
  if (-not $hadImgBefore) { throw "Failed to seed clipboard image pre-condition" }

  # Test B: Drag across line 1 of real document text inside Notepad (locate line 1 via UIA DocumentRange with DPI fallback).
  $dragY = $nr.T + 135
  $dragX1 = $nr.L + 35
  $dragX2 = $nr.L + 460
  try {
    $npAuto = [System.Windows.Automation.AutomationElement]::FromHandle($npHwnd)
    $docCond = New-Object System.Windows.Automation.PropertyCondition(
      [System.Windows.Automation.AutomationElement]::ControlTypeProperty,
      [System.Windows.Automation.ControlType]::Document
    )
    $docEl = $npAuto.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $docCond)
    if ($docEl -ne $null) {
      $docPat = $null
      if ($docEl.TryGetCurrentPattern([System.Windows.Automation.TextPattern]::Pattern, [ref]$docPat)) {
        $lRects = $docPat.DocumentRange.GetBoundingRectangles()
        if ($lRects.Length -gt 0 -and $lRects[0].Width -gt 80) {
          $r0 = $lRects[0]
          $dragX1 = [int][Math]::Round($r0.Left + 8)
          $dragX2 = [int][Math]::Round([Math]::Min($r0.Right - 8, $r0.Left + 420))
          $dragY = [int][Math]::Round($r0.Top + ($r0.Height * 0.5))
        }
      }
    }
  } catch {}
  [QbTest]::Drag($dragX1, $dragY, $dragX2, $dragY)

  $selPreview = ""
  try {
    $uEl = [System.Windows.Automation.AutomationElement]::FromPoint((New-Object System.Windows.Point($dragX2, $dragY)))
    $uPat = $null
    if ($uEl -ne $null -and $uEl.TryGetCurrentPattern([System.Windows.Automation.TextPattern]::Pattern, [ref]$uPat)) {
      $selPreview = (($uPat.GetSelection() | ForEach-Object { $_.GetText(120) }) -join "").Trim()
    }
  } catch {}
  "Test B UIA selection preview: [$selPreview]"

  $qb = [IntPtr]::Zero
  $visB = $false
  for ($i = 0; $i -lt 25; $i++) {
    Start-Sleep -Milliseconds 120
    $qb = [QbTest]::FindTitle([uint32]$proc.Id, "pocketAI 划词")
    if ($qb -ne [IntPtr]::Zero -and [QbTest]::IsWindowVisible($qb)) {
      $visB = $true
      break
    }
  }
  $fgAfterDrag = [QbTest]::GetForegroundWindow()
  $qr = New-Object QbTest+R
  if ($visB) { [void][QbTest]::GetWindowRect($qb, [ref]$qr) }
  $hasImgAfter = [System.Windows.Forms.Clipboard]::ContainsImage()
  "Test B (document drag -> pill): visible=$visB rect=($($qr.L),$($qr.T),$($qr.Rr),$($qr.B)) dragY=$dragY fgSameAsNotepad=$($fgAfterDrag -eq $npHwnd) clipboardImagePreserved=$hasImgAfter"
  if (-not $visB) { throw "Quickbar pill did not appear after dragging document text" }
  if (-not $hasImgAfter) { throw "Clipboard image was lost after quickbar selection capture" }
  if ($qr.B -gt ($dragY + 30)) { throw "Quickbar pill was not placed above selection: bottom=$($qr.B) dragY=$dragY" }

  Start-Sleep -Milliseconds 350
  $capX = [Math]::Max(0, [Math]::Min($qr.L, $dragX1) - 30)
  $capY = [Math]::Max(0, $qr.T - 20)
  $capW = [Math]::Max($qr.Rr, $dragX2 + 120) - $capX + 30
  $capH = ($dragY + 90) - $capY
  [QbTest]::CaptureRegion($capX, $capY, $capW, $capH, "$shotsDir\quickbar-pill.png")
  "Saved screenshot: $shotsDir\quickbar-pill.png"

  # Test B2: Drag the pill via its left grip by (+90, -25) -> window must actually move.
  $qbW = $qr.Rr - $qr.L
  $qbH = $qr.B - $qr.T
  $gripX = $qr.L + [int][Math]::Round($qbW * 0.044)
  $gripY = $qr.T + [int][Math]::Round($qbH * 0.50)
  [QbTest]::Drag($gripX, $gripY, $gripX + 90, $gripY - 25)
  Start-Sleep -Milliseconds 250
  $qrMoved = New-Object QbTest+R
  [void][QbTest]::GetWindowRect($qb, [ref]$qrMoved)
  $dx = $qrMoved.L - $qr.L
  $dy = $qrMoved.T - $qr.T
  "Test B2 (pill drag): before=($($qr.L),$($qr.T)) after=($($qrMoved.L),$($qrMoved.T)) delta=($dx,$dy)"
  if ($dx -lt 40) { throw "Quickbar pill did not move when dragged by grip (dx=$dx, dy=$dy)" }

  # Test C: Click '解释' on the moved pill -> Answer Card expands near moved pill position.
  $qbW2 = $qrMoved.Rr - $qrMoved.L
  $qbH2 = $qrMoved.B - $qrMoved.T
  $explainX = $qrMoved.L + [int][Math]::Round($qbW2 * 0.415)
  $explainY = $qrMoved.T + [int][Math]::Round($qbH2 * 0.50)
  [QbTest]::Click($explainX, $explainY)

  $cardExpanded = $false
  $cr = New-Object QbTest+R
  for ($i = 0; $i -lt 30; $i++) {
    Start-Sleep -Milliseconds 150
    if ([QbTest]::IsWindowVisible($qb)) {
      [void][QbTest]::GetWindowRect($qb, [ref]$cr)
      if (($cr.B - $cr.T) -gt 240) {
        $cardExpanded = $true
        break
      }
    }
  }
  "Test C (click 解释 -> card expanded): expanded=$cardExpanded rect=($($cr.L),$($cr.T),$($cr.Rr),$($cr.B))"
  if (-not $cardExpanded) { throw "Answer Card did not expand after clicking 解释" }

  Start-Sleep $AnswerWaitSec
  [void][QbTest]::GetWindowRect($qb, [ref]$cr)
  "Test C after wait: rect=($($cr.L),$($cr.T),$($cr.Rr),$($cr.B)) dragY=$dragY"
  $cCapX = [Math]::Max(0, [Math]::Min($cr.L, $dragX1) - 30)
  $cCapY = [Math]::Max(0, [Math]::Min($cr.T, $dragY - 40) - 20)
  $cCapR = [Math]::Max($cr.Rr, $dragX2 + 120) + 30
  $cCapB = [Math]::Max($cr.B, $dragY + 90) + 20
  $cCapW = $cCapR - $cCapX
  $cCapH = $cCapB - $cCapY
  [QbTest]::CaptureRegion($cCapX, $cCapY, $cCapW, $cCapH, "$shotsDir\quickbar-card.png")
  "Saved screenshot: $shotsDir\quickbar-card.png"

  # Test D: Clicking outside unpinned card (in Notepad's uncovered document area) dismisses it cleanly.
  $outX = $dragX1 + 20
  if ($cr.B -le ($dragY + 20)) {
    $outY = [Math]::Max($cr.B + 35, $dragY + 45)
  } else {
    $outY = [Math]::Max($nr.T + 100, $dragY - 40)
  }
  [QbTest]::Click($outX, $outY)
  $visD = $true
  for ($i = 0; $i -lt 10; $i++) {
    Start-Sleep -Milliseconds 150
    $visD = [QbTest]::IsWindowVisible($qb)
    if (-not $visD) { break }
  }
  "Test D (outside click at $outX,$outY dismiss): visible=$visD"
  if ($visD) { throw "Quickbar card did not hide on outside click" }

  # Test E: Trigger pill again, open Doubao-style '⋯' more menu (verify height growth & screenshot), then click '×' close button.
  Start-Sleep -Milliseconds 350
  [QbTest]::Drag($dragX1, $dragY, $dragX2, $dragY)
  $visE1 = $false
  $qrE = New-Object QbTest+R
  for ($i = 0; $i -lt 25; $i++) {
    Start-Sleep -Milliseconds 120
    if ([QbTest]::IsWindowVisible($qb)) {
      $visE1 = $true
      [void][QbTest]::GetWindowRect($qb, [ref]$qrE)
      break
    }
  }
  if (-not $visE1) { throw "Quickbar pill did not re-appear for Test E" }
  $pillW_E = $qrE.Rr - $qrE.L
  $pillH_E = $qrE.B - $qrE.T
  $moreX = $qrE.Rr - [int][Math]::Round($pillW_E * 0.095)
  $moreY = $qrE.T + [int][Math]::Round($pillH_E * 0.50)
  [QbTest]::Click($moreX, $moreY)
  $moreExpanded = $false
  $qrMore = New-Object QbTest+R
  for ($i = 0; $i -lt 15; $i++) {
    Start-Sleep -Milliseconds 100
    [void][QbTest]::GetWindowRect($qb, [ref]$qrMore)
    if (($qrMore.B - $qrMore.T) -gt 140) {
      $moreExpanded = $true
      break
    }
  }
  "Test E1 (pill ⋯ more menu at $moreX,$moreY): expanded=$moreExpanded rect=($($qrMore.L),$($qrMore.T),$($qrMore.Rr),$($qrMore.B))"
  if (-not $moreExpanded) { throw "Quickbar ⋯ more menu did not expand" }
  Start-Sleep -Milliseconds 200
  [QbTest]::CaptureRegion([Math]::Max(0, $qrMore.L - 12), [Math]::Max(0, $qrMore.T - 12), ($qrMore.Rr - $qrMore.L) + 24, ($qrMore.B - $qrMore.T) + 24, "$shotsDir\quickbar-more-menu.png")
  "Saved screenshot: $shotsDir\quickbar-more-menu.png"

  $closeX = $qrMore.Rr - [int][Math]::Round(($qrMore.Rr - $qrMore.L) * 0.049)
  $closeY = $qrMore.B - [int][Math]::Round($pillH_E * 0.50)
  [QbTest]::Click($closeX, $closeY)
  $visE2 = $true
  for ($i = 0; $i -lt 10; $i++) {
    Start-Sleep -Milliseconds 120
    $visE2 = [QbTest]::IsWindowVisible($qb)
    if (-not $visE2) { break }
  }
  "Test E2 (pill × close button at $closeX,$closeY): visible=$visE2"
  if ($visE2) { throw "Quickbar pill did not close when clicking its × button" }

  "ALL QUICKBAR E2E CHECKS PASSED"
} finally {
  if ($npHwnd -ne [IntPtr]::Zero) {
    try {
      [void][QbTest]::SetForegroundWindow($npHwnd)
      Start-Sleep -Milliseconds 120
      [System.Windows.Forms.SendKeys]::SendWait("^w")
      Start-Sleep -Milliseconds 250
    } catch {}
  }
  Stop-Process -Name pocketAI, pocketai-v2, $procName -Force -ErrorAction SilentlyContinue
  Remove-Item Env:\POCKETAI_CONFIG_DIR -ErrorAction SilentlyContinue
  if (-not $UseRealConfig -and (Test-Path $isoDir)) {
    Remove-Item $isoDir -Recurse -Force -ErrorAction SilentlyContinue
  }
  if (Test-Path $docPath) {
    Remove-Item $docPath -Force -ErrorAction SilentlyContinue
  }
}
