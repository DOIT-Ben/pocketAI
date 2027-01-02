param(
  [string]$ExePath = (Join-Path $env:LOCALAPPDATA "Programs\pocketAI\pocketAI.exe"),
  [string]$Arg = "--settings",
  [string]$Title = ("pocketAI " + [char]0x8BBE + [char]0x7F6E),
  [int]$Runs = 3,
  [switch]$Isolated,
  [switch]$Prewarm
)
$ErrorActionPreference = "Stop"
$env:LIB = ""
Add-Type -AssemblyName System.Drawing
Add-Type -ReferencedAssemblies System.Drawing @'
using System; using System.Drawing; using System.Runtime.InteropServices;
public class W {
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowW(string c, string t);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  public struct R { public int L,T,Rr,B; }
  // fraction of sampled pixels that are neither black nor fully transparent
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern int GetWindowLong(IntPtr h, int i);
  // revealed = on-screen and no longer a layered (alpha 0) parked window
  public static bool OnScreen(IntPtr h) { R r; GetWindowRect(h, out r); return r.L > -10000 && r.T > -10000 && (GetWindowLong(h, -20) & 0x80000) == 0; }
  public static int[] Rect(IntPtr h) { R r; GetWindowRect(h, out r); return new int[]{r.L,r.T,r.Rr,r.B}; }
  public static double Painted(IntPtr h) {
    R r; GetWindowRect(h, out r); int w=r.Rr-r.L, hh=r.B-r.T; if (w<=0||hh<=0) return -1;
    using (Bitmap b = new Bitmap(w,hh)) {
      using (Graphics g = Graphics.FromImage(b)) { IntPtr dc=g.GetHdc(); PrintWindow(h,dc,2); g.ReleaseHdc(dc); }
      int n=0, hit=0;
      for (int y=hh/8; y<hh; y+=hh/16) for (int x=w/8; x<w; x+=w/16) { n++; Color c=b.GetPixel(x,y); if (c.R+c.G+c.B>60) hit++; }
      return (double)hit/n;
    }
  }
}
'@
[W]::SetProcessDPIAware() | Out-Null
if ($Isolated) {
  $iso = Join-Path $env:TEMP ("pocketai-measure-" + [guid]::NewGuid().ToString("N").Substring(0,8))
  New-Item -ItemType Directory -Force $iso | Out-Null
  $env:POCKETAI_CONFIG_DIR = $iso
  $mainProc = Start-Process $ExePath -PassThru
  Start-Sleep 7
}
for ($i = 1; $i -le $Runs; $i++) {
  $h = [W]::FindWindowW([NullString]::Value, $Title)
  if ($h -ne [IntPtr]::Zero) { [W]::PostMessage($h, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null; Start-Sleep 2 }
  if ($Prewarm) {
    $mh = [W]::FindWindowW([NullString]::Value, "pocketAI")
    $rc = [W]::Rect($mh); $w = $rc[2]-$rc[0]; $hh = $rc[3]-$rc[1]
    [W]::SetCursorPos($rc[0] + [int]($w*0.5), $rc[1] + [int]($hh*0.5)) | Out-Null; Start-Sleep -Milliseconds 150
    [W]::SetCursorPos($rc[0] + [int]($w*0.802), $rc[1] + [int]($hh*0.043)) | Out-Null
    Start-Sleep -Milliseconds 900
  }
  $sw = [Diagnostics.Stopwatch]::StartNew()
  Start-Process $ExePath -ArgumentList $Arg | Out-Null
  $tSpawn = $sw.ElapsedMilliseconds
  $tWin = -1; $tVis = -1; $tPaint = -1; $tFull = -1
  while ($sw.ElapsedMilliseconds -lt 6000) {
    $h = [W]::FindWindowW([NullString]::Value, $Title)
    if ($h -ne [IntPtr]::Zero) {
      if ($tWin -lt 0) { $tWin = $sw.ElapsedMilliseconds }
      if ([W]::IsWindowVisible($h) -and [W]::OnScreen($h)) {
        if ($tVis -lt 0) { $tVis = $sw.ElapsedMilliseconds }
        $f = [W]::Painted($h)
        if ($tPaint -lt 0 -and $f -gt 0.05) { $tPaint = $sw.ElapsedMilliseconds }
        if ($f -gt 0.6) { $tFull = $sw.ElapsedMilliseconds; break }
      }
    }
    Start-Sleep -Milliseconds 15
  }
  "run ${i}: spawn=${tSpawn}ms  window-exists=${tWin}ms  visible=${tVis}ms  first-paint=${tPaint}ms  content-full=${tFull}ms"
  Start-Sleep 1
}
$h = [W]::FindWindowW([NullString]::Value, $Title)
if ($h -ne [IntPtr]::Zero) { [W]::PostMessage($h, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null }
if ($Isolated -and $mainProc) { Stop-Process -Id $mainProc.Id -Force -ErrorAction SilentlyContinue; Start-Sleep 1; Remove-Item $iso -Recurse -Force -ErrorAction SilentlyContinue }




