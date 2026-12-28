param(
  [string]$ExePath = (Join-Path $PSScriptRoot "..\src-tauri\target\release\pocketai-v2.exe"),
  [string]$ShotDir = (Join-Path $PSScriptRoot "..\docs\images")
)
$ErrorActionPreference = "Stop"
$env:LIB = ""
Add-Type -AssemblyName System.Drawing

$src = @'
using System; using System.Text; using System.Drawing; using System.Runtime.InteropServices; using System.Net; using System.Net.Sockets;
public class BridgeE2E {
 delegate bool EP(IntPtr h, IntPtr l);
 [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
 [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr value);
 [DllImport("user32.dll")] static extern bool EnumWindows(EP p, IntPtr l);
 [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
 [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
 [DllImport("user32.dll")] static extern bool IsIconic(IntPtr h);
 [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out R r);
 [DllImport("user32.dll")] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
 [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
 public struct R { public int L,T,Rr,B; }
 public static IntPtr FindTitle(uint pid, string title) {
  IntPtr f = IntPtr.Zero;
  EnumWindows(delegate(IntPtr h, IntPtr l) {
   uint p; GetWindowThreadProcessId(h, out p);
   if (p == pid && IsWindowVisible(h) && !IsIconic(h)) {
    R r; GetWindowRect(h, out r);
    if ((r.Rr - r.L) > 300 && (r.B - r.T) > 400) {
     StringBuilder t = new StringBuilder(128); GetWindowText(h, t, 128);
     if (t.ToString() == title) { f = h; return false; }
    }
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
 public static string RawHttp(int port, string rawReq) {
  using (TcpClient c = new TcpClient("127.0.0.1", port)) {
   c.ReceiveTimeout = 5000;
   c.SendTimeout = 5000;
   NetworkStream s = c.GetStream();
   byte[] reqBytes = Encoding.UTF8.GetBytes(rawReq);
   s.Write(reqBytes, 0, reqBytes.Length);
   s.Flush();
   byte[] buf = new byte[4096];
   var ms = new System.IO.MemoryStream();
   int n;
   while ((n = s.Read(buf, 0, buf.Length)) > 0) { ms.Write(buf, 0, n); }
   return Encoding.UTF8.GetString(ms.ToArray());
  }
 }
}
'@
Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition $src
try { [void][BridgeE2E]::SetProcessDpiAwarenessContext([IntPtr](-4)) } catch {}
[void][BridgeE2E]::SetProcessDPIAware()

if (-not (Test-Path -LiteralPath $ExePath)) {
  throw "Exe not found: $ExePath"
}

Stop-Process -Name pocketAI, pocketai-v2 -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 700

$iso = Join-Path $env:TEMP ("pocketai-e2e-bridge-" + [Guid]::NewGuid().ToString("N").Substring(0, 8))
New-Item -ItemType Directory -Force $iso | Out-Null

# Start lightweight local mock Ollama server on ephemeral loopback port
$ollamaListener = New-Object System.Net.Sockets.TcpListener([System.Net.IPAddress]::Loopback, 0)
$ollamaListener.Start()
$ollamaPort = ([System.Net.IPEndPoint]$ollamaListener.LocalEndpoint).Port
$ollamaJob = [powershell]::Create().AddScript({
  param($listener)
  for ($i = 0; $i -lt 6; $i++) {
    try {
      $client = $listener.AcceptTcpClient()
      $stream = $client.GetStream()
      $buf = New-Object byte[] 8192
      $n = $stream.Read($buf, 0, $buf.Length)
      $req = [Text.Encoding]::UTF8.GetString($buf, 0, $n)
      if ($req -match "GET /api/tags") {
        $body = '{"models":[{"name":"qwen2.5:1.5b"}]}'
      } elseif ($req -match "Continuation:") {
        $body = '{"response":"without polluting main chat history"}'
      } else {
        $body = '{"response":"[\"继续对比本地与网页路由延迟\",\"补充并发压测脚本\",\"检查扩展权限最小化\"]"}'
      }
      $b = [Text.Encoding]::UTF8.GetBytes($body)
      $resp = "HTTP/1.1 200 OK`r`nContent-Type: application/json`r`nContent-Length: $($b.Length)`r`nConnection: close`r`n`r`n$body"
      $rb = [Text.Encoding]::UTF8.GetBytes($resp)
      $stream.Write($rb, 0, $rb.Length)
      $stream.Flush()
      $client.Close()
    } catch { break }
  }
}).AddArgument($ollamaListener)
$ollamaAsync = $ollamaJob.BeginInvoke()

$settingsJson = @{
  theme = "light"
  hotkey = "Ctrl+Space"
  capture_hotkey = "Ctrl+Shift+D"
  client = "deepseek"
  pinned = $false
  zoom_percent = 100
} | ConvertTo-Json
[IO.File]::WriteAllText((Join-Path $iso "settings.json"), $settingsJson, (New-Object Text.UTF8Encoding($false)))

$bridgeJson = @{
  enabled = $true
  port = 0
  token = "a1b2c3d4e5f60718293a4b5c6d7e8f90"
  allow_silent_complete = $false
  ollama_url = "http://127.0.0.1:$ollamaPort"
  ollama_model = "qwen2.5:1.5b"
} | ConvertTo-Json
[IO.File]::WriteAllText((Join-Path $iso "bridge.json"), $bridgeJson, (New-Object Text.UTF8Encoding($false)))

$env:POCKETAI_CONFIG_DIR = $iso

try {
  $proc = Start-Process $ExePath -PassThru
  $stateFile = Join-Path $iso "bridge-state.json"
  $state = $null
  for ($i = 0; $i -lt 30; $i++) {
    Start-Sleep -Milliseconds 300
    if (Test-Path -LiteralPath $stateFile) {
      $state = Get-Content -LiteralPath $stateFile -Raw | ConvertFrom-Json
      break
    }
  }
  if ($null -eq $state) { throw "bridge-state.json was not created!" }
  $port = [int]$state.port
  $token = [string]$state.token
  Write-Output ("DISCOVERY_OK port=" + $port + " tokenLen=" + $token.Length)

  # Wait for initial webview load
  Start-Sleep 5

  # 1. Health check (no auth, must not leak token)
  $healthRaw = [BridgeE2E]::RawHttp($port, "GET /v1/bridge/health HTTP/1.1`r`nHost: 127.0.0.1:$port`r`nConnection: close`r`n`r`n")
  if ($healthRaw -notmatch "HTTP/1.1 200 OK") { throw "Health failed: $healthRaw" }
  if ($healthRaw.Contains($token)) { throw "SECURITY FAIL: health leaked token!" }
  Write-Output "CHECK_1_HEALTH_OK"

  # 2. Unauthorized /ask -> 401
  $unauthRaw = [BridgeE2E]::RawHttp($port, "POST /v1/bridge/ask HTTP/1.1`r`nHost: 127.0.0.1:$port`r`nContent-Length: 16`r`nConnection: close`r`n`r`n{`"text`":`"hello`"}")
  if ($unauthRaw -notmatch "HTTP/1.1 401 Unauthorized") { throw "Expected 401: $unauthRaw" }
  Write-Output "CHECK_2_AUTH_401_OK"

  # 3. DNS rebinding Host: evil.com -> 403
  $rebindRaw = [BridgeE2E]::RawHttp($port, "GET /v1/bridge/health HTTP/1.1`r`nHost: evil.com`r`nConnection: close`r`n`r`n")
  if ($rebindRaw -notmatch "HTTP/1.1 403 Forbidden") { throw "Expected 403 DNS rebinding: $rebindRaw" }
  Write-Output "CHECK_3_DNS_REBIND_403_OK"

  # 4. CORS allow chrome-extension & DSH loopback, reject evil origin
  $corsOk = [BridgeE2E]::RawHttp($port, "OPTIONS /v1/bridge/ask HTTP/1.1`r`nHost: 127.0.0.1:$port`r`nOrigin: http://127.0.0.1:3080`r`nConnection: close`r`n`r`n")
  if ($corsOk -notmatch "HTTP/1.1 204 No Content" -or $corsOk -notmatch "Access-Control-Allow-Origin: http://127.0.0.1:3080") {
    throw "Expected 204 CORS allow for DSH: $corsOk"
  }
  $corsBad = [BridgeE2E]::RawHttp($port, "OPTIONS /v1/bridge/ask HTTP/1.1`r`nHost: 127.0.0.1:$port`r`nOrigin: https://evil.example`r`nConnection: close`r`n`r`n")
  if ($corsBad -notmatch "HTTP/1.1 403 Forbidden") { throw "Expected 403 CORS deny: $corsBad" }
  Write-Output "CHECK_4_CORS_OK"

  # 5. GET /v1/bridge/actions
  $actRaw = [BridgeE2E]::RawHttp($port, "GET /v1/bridge/actions HTTP/1.1`r`nHost: 127.0.0.1:$port`r`nAuthorization: Bearer $token`r`nConnection: close`r`n`r`n")
  if ($actRaw -notmatch "HTTP/1.1 200 OK" -or $actRaw -notmatch "translate") { throw "Actions failed: $actRaw" }
  Write-Output "CHECK_5_ACTIONS_OK"

  # 6. POST /v1/bridge/complete (next_prompts via mock Ollama)
  $compBody = '{"mode":"next_prompts","conversation":[{"role":"user","content":"讲一下本地桥接器的架构"},{"role":"assistant","content":"采用 127.0.0.1 鉴权与独立对话槽实现。"}],"count":3}'
  $compLen = [Text.Encoding]::UTF8.GetByteCount($compBody)
  $compRaw = [BridgeE2E]::RawHttp($port, "POST /v1/bridge/complete HTTP/1.1`r`nHost: 127.0.0.1:$port`r`nAuthorization: Bearer $token`r`nContent-Type: application/json`r`nContent-Length: $compLen`r`nConnection: close`r`n`r`n$compBody")
  if ($compRaw -notmatch "ollama:qwen2.5:1.5b" -or $compRaw -notmatch "补充并发压测脚本") { throw "Complete Ollama failed: $compRaw" }
  Write-Output "CHECK_6_COMPLETE_OLLAMA_OK"

  # 7. POST /v1/bridge/complete (ghost_complete via mock Ollama)
  $ghostBody = '{"mode":"ghost_complete","draft":"Route sidecar questions"}'
  $ghostLen = [Text.Encoding]::UTF8.GetByteCount($ghostBody)
  $ghostRaw = [BridgeE2E]::RawHttp($port, "POST /v1/bridge/complete HTTP/1.1`r`nHost: 127.0.0.1:$port`r`nAuthorization: Bearer $token`r`nContent-Type: application/json`r`nContent-Length: $ghostLen`r`nConnection: close`r`n`r`n$ghostBody")
  if ($ghostRaw -notmatch "without polluting main chat history") { throw "Ghost complete failed: $ghostRaw" }
  Write-Output "CHECK_7_GHOST_COMPLETE_OK"

  # 8. POST /v1/bridge/complete (explicit heuristic fallback)
  $heurBody = '{"mode":"next_prompts","provider":"heuristic","conversation":[{"role":"assistant","content":"测试代码报错 Exception 失败"}],"count":3}'
  $heurLen = [Text.Encoding]::UTF8.GetByteCount($heurBody)
  $heurRaw = [BridgeE2E]::RawHttp($port, "POST /v1/bridge/complete HTTP/1.1`r`nHost: 127.0.0.1:$port`r`nAuthorization: Bearer $token`r`nContent-Type: application/json`r`nContent-Length: $heurLen`r`nConnection: close`r`n`r`n$heurBody")
  if ($heurRaw -notmatch '"provider_used":"heuristic"') { throw "Heuristic fallback failed: $heurRaw" }
  Write-Output "CHECK_8_HEURISTIC_OK"

  # 9. POST /v1/bridge/ask (sidecar + include_context) & capture real screenshot!
  $askBody = '{"client":"deepseek","action":"explain","text":"Cordis Spatiotemporal Composability","context":"DeepSeek Harness uses Cordis plugins so every capability composes cleanly without polluting core runtime.","include_context":true,"session_mode":"sidecar","source":"dsh"}'
  $askLen = [Text.Encoding]::UTF8.GetByteCount($askBody)
  $askRaw = [BridgeE2E]::RawHttp($port, "POST /v1/bridge/ask HTTP/1.1`r`nHost: 127.0.0.1:$port`r`nAuthorization: Bearer $token`r`nContent-Type: application/json`r`nContent-Length: $askLen`r`nConnection: close`r`n`r`n$askBody")
  if ($askRaw -notmatch "HTTP/1.1 200 OK" -or $askRaw -notmatch '"session_mode":"sidecar"') { throw "Ask sidecar failed: $askRaw" }
  Write-Output "CHECK_9_ASK_SIDECAR_OK"

  Start-Sleep 6
  $hMain = [BridgeE2E]::FindTitle([uint32]$proc.Id, "pocketAI")
  if ($hMain -eq [IntPtr]::Zero) { throw "Main window not visible after bridge ask!" }
  New-Item -ItemType Directory -Force $ShotDir | Out-Null
  [BridgeE2E]::Save($hMain, (Join-Path $ShotDir "main-bridge-sidecar.png"))
  Write-Output ("SHOT_SIDECAR_SAVED=" + (Get-Item (Join-Path $ShotDir "main-bridge-sidecar.png")).Length)

  # 10. Clean Settings screenshot with standard http://127.0.0.1:11434 Ollama URL
  Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
  Start-Sleep -Milliseconds 700
  $cleanBridge = @{
    enabled = $true
    port = 37123
    token = "a1b2c3d4e5f60718293a4b5c6d7e8f90"
    allow_silent_complete = $false
    ollama_url = "http://127.0.0.1:11434"
    ollama_model = "qwen2.5:1.5b"
  } | ConvertTo-Json
  [IO.File]::WriteAllText((Join-Path $iso "bridge.json"), $cleanBridge, (New-Object Text.UTF8Encoding($false)))
  $proc2 = Start-Process $ExePath -ArgumentList "--settings-bridge" -PassThru
  Start-Sleep 5
  $hSet = [BridgeE2E]::FindTitle([uint32]$proc2.Id, "pocketAI 设置")
  if ($hSet -ne [IntPtr]::Zero) {
    [BridgeE2E]::Save($hSet, (Join-Path $ShotDir "settings-bridge-light.png"))
    Write-Output ("SHOT_SETTINGS_SAVED=" + (Get-Item (Join-Path $ShotDir "settings-bridge-light.png")).Length)
  }

  Write-Output "ALL_BRIDGE_E2E_PASSED"
} finally {
  Stop-Process -Name pocketAI, pocketai-v2 -Force -ErrorAction SilentlyContinue
  try { $ollamaListener.Stop() } catch {}
  try { $ollamaJob.Dispose() } catch {}
  Remove-Item Env:\POCKETAI_CONFIG_DIR -ErrorAction SilentlyContinue
  Remove-Item $iso -Recurse -Force -ErrorAction SilentlyContinue
}
