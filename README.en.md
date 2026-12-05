[简体中文](README.md) · English

<p align="center">
  <img src="docs/assets/logo.png" width="160" alt="pocketAI pocket mark" />
</p>

<h1 align="center">pocketAI</h1>
<p align="center"><strong>Your chat client, one shortcut away.</strong><br>A compact Windows chat window with always-on-top controls and global shortcuts.</p>
<p align="center">
  <a href="https://github.com/DOIT-Ben/pocketAI/releases"><img src="https://img.shields.io/github/v/release/DOIT-Ben/pocketAI" alt="Release" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="MIT License" /></a>
  <img src="https://img.shields.io/badge/platform-Windows%20x64-5240D3" alt="Windows x64" />
</p>

Press the shortcut to open pocketAI while you read, plan a lesson, or write code. Press it again to return to your work.

**[Download the latest release →](https://github.com/DOIT-Ben/pocketAI/releases/latest)** · [Report an issue](https://github.com/DOIT-Ben/pocketAI/issues) · [Changelog](CHANGELOG.md)

This independent community app opens the official chat websites for DeepSeek, Doubao, Qianwen and Kimi. Select a client from the title bar.

A skippable introduction appears on first use and can be reopened from Settings. See the [changelog](CHANGELOG.md) for version history.

## Why use it?

| Feature | What it helps with |
| --- | --- |
| Global shortcuts | Open or hide the same window without losing your current conversation. |
| Wake on the pointer's display | Center when changing displays and retain the last position and size on the same display. |
| Always on top | Ask questions while reading a document, browsing, or coding. The pin control is in the title bar. |
| Regular website sign-in | Each client keeps its own sign-in, conversation history and attachments. No separate API key is needed. |
| Selected-text import | Bring selected text into a draft to translate, explain, or ask about it. Existing drafts are preserved; you review and send. |
| Persistent chat modes | Apply translation, explanation, questions, polishing or summarization to drafts on all four clients. Each prompt is visible in the composer. |
| Compact and reading layouts | Use the compact window for quick questions and the wider layout for longer answers. Resize from any edge or corner. |
| Settings tabs | Switch between Window, Shortcuts, Selection, Quick Commands, and Chat Modes. Edits stay in place and Save stays at the bottom. |
| Smooth window frame | Rounded corners stay visible while dragging, with animated feedback on buttons and switches. |

Useful for follow-up questions while researching, lesson preparation, translating passages, and quick coding questions. Sign-in and the hosted model service require internet access. Each provider manages its website, pricing and session expiry.

## Keep side questions in the window and the main task focused

Use pocketAI for a quick explanation, translation, or rewrite, then return to your main task in DSH (DeepSeek Harness) or another tool. The current window runs independently and does not read or write DSH sessions. Content joins the main task only when you manually bring it back.

- **No API key or use of DSH's configured API quota.** The current app uses the website chat rather than DSH's model provider, and pocketAI does not bill by token. This does not mean inference uses no tokens or that website access is permanently free or unlimited; the website's current terms and availability apply.
- **Separate side conversations from main-task context.** Questions and answers left in pocketAI are not automatically appended to the main session, avoiding unrelated history in later main-task requests. The website conversation still has its own history; start a new website chat to separate topics there.
- **Avoid unnecessary context growth.** Keeping side questions outside the main session can limit later input volume. Actual API charges and cache hits depend on the provider and request content. Appending a question does not necessarily invalidate a cached prefix, and no fixed savings are promised. See the [official DeepSeek caching guide](https://api-docs.deepseek.com/guides/kv_cache/).
- **Load the official website without a project-operated relay.** pocketAI adds no project-operated model gateway or relay to the chat path. Connectivity, website load, sign-in state, and page changes still affect operation; neither uninterrupted service nor the lowest latency is guaranteed.

### DSH plugin direction (planned; not in the current release)

The source directory `plugins/dsh-reflex` contains a standalone prototype, outside the current Windows release. Version 0.1.1 was installed and checked in an isolated Windows DSH `0.1.5-rc.2` instance for window wake and manual preview/fill-back. The 0.2.0 development prototype adds one-click draft handoff, verified through real HTTP → helper process → pipe → window WebView on an isolated test page, preserving existing drafts without automatic sending. Existing installations retain copy/open, manual reply copy, preview and confirmed fill-back. System clipboard access, the complete logged-in website round trip and automatic reply extraction remain unverified or future work. See the [ADR-0002 stage record](docs/adr/0002-review.md).

Retain the website window and its text-processing modes. An entry beside the DSH composer would let users explicitly pass a draft or selected text to the independent window for polishing, translation, summarization, or another mode. Only after user confirmation would a result return to the original DSH draft, without automatic sending or importing the entire side conversation into the main session.

This direction relies on processing in the independent website window, rather than calling DSH's current model API for supposedly free rewrites or injecting persistent text-processing modes into the main task's system prompt. Draft transfer, result extraction, and fill-back still require feasibility and compatibility checks; manual copy should remain available if reliable fill-back is unavailable. Once the user sends a returned result to DSH, it becomes main-task context and is billed normally by that model provider.

## Scope and limitations

pocketAI saves the window switching needed for a quick question: summon the same chat with a shortcut, ask, and tuck it away. It provides the desktop window and selected-text interactions; the selected website supplies answers, accounts and conversation history.

- **Windows x64 only; macOS is not supported yet.** The current host uses WinForms, WebView2, and Windows window APIs. A Mac version needs a separate native host; this EXE will not install on macOS.
- Requires internet access and the website account. There is no offline model, independent API service, or model-provider switch. Website changes, connectivity, and service load can affect the experience.
- Capture happens on an explicit action. Filling a request never sends it automatically; personal drafts are preserved and the request can be copied instead. Capture compatibility varies by application; manual copy and import remains available.
- Releases remain unsigned. Physical mixed-DPI multi-monitor acceptance is still outstanding; see the [bug registry and verification evidence](https://github.com/DOIT-Ben/pocketAI/tree/main/docs/bug-records).

## Help polish the window

Tell us where pocketAI fits into your work and what gets in the way. For bugs, include the application and Windows versions, display scaling, steps, expected behavior, and screenshots without private conversations. Search [existing issues](https://github.com/DOIT-Ben/pocketAI/issues) first. Focused fixes, documentation improvements, and compatibility reports are welcome; see the [contributing guide](CONTRIBUTING.md).

## See it in action

These images show pocketAI windows rendered in an isolated test environment. The main and reading windows display a local sample conversation. The application interface is currently in Chinese.

<table>
  <tr>
    <td align="center"><strong>Default window</strong><br>About 900 × 1200 pixels, with pin and resize controls.<br><br><img src="docs/assets/screenshots/compact.png" width="360" alt="pocketAI default window with a sample conversation" /></td>
    <td align="center"><strong>Reading layout</strong><br>A landscape preset for the same conversation.<br><br><img src="docs/assets/screenshots/reading.png" width="480" alt="pocketAI reading layout with a sample conversation" /></td>
  </tr>
</table>

<details>
<summary>More screenshots: selected text, settings, and introduction</summary>

### Bring text into a draft, then review and send

Choose Translate, Explain, or Ask in one toolbar. Existing drafts are preserved, and inserting a request never sends it automatically.

<img src="docs/assets/screenshots/selected-text.png" width="430" alt="pocketAI selected-text toolbar with translate, explain, and ask buttons" />

### Settings and first-use introduction

Settings has five tabs, with scrolling confined to the current page. A skippable four-step introduction helps on first use.

<table>
  <tr>
    <td align="center"><img src="docs/assets/screenshots/settings.png" width="380" alt="Five pocketAI settings tabs with Save fixed at the bottom" /></td>
    <td align="center"><img src="docs/assets/screenshots/getting-started.png" width="380" alt="pocketAI introduction: official website sign-in without an API key" /></td>
  </tr>
</table>

</details>

## Download and install

Choose a file from [Releases](https://github.com/DOIT-Ben/pocketAI/releases/latest):

| File | How to use it |
| --- | --- |
| `pocketAI-1.2.9-Setup-x64.exe` | Run the installer. It installs for the current user without administrator privileges, with optional desktop and startup shortcuts. Uninstall through Windows Apps. |
| `pocketAI-1.2.9-Windows-x64.zip` | Extract the entire folder and run `pocketAI.exe`. Keep all dependency DLLs beside the executable. |
| `SHA256SUMS.txt` | Verify the downloaded files against their SHA-256 checksums. GitHub also provides source archives. |

Requires **Windows 10/11 x64, .NET Framework 4.8, and WebView2 Evergreen Runtime**. V1 has been verified on Windows 11; Windows 10 has not been validated across devices. The installer checks prerequisites and points to [Microsoft WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) or [.NET Framework 4.8](https://dotnet.microsoft.com/download/dotnet-framework/net48) if needed. It does not silently download other software. A native ARM64 build is not available.

Current releases are unsigned, so Windows may display an unknown-publisher prompt. See the [signing policy](docs/code-signing.md). Download from this repository's Releases and verify the checksum:

```powershell
Get-FileHash .\pocketAI-1.2.9-Setup-x64.exe -Algorithm SHA256
```

If you use DeepSeek-Reflex v1.1.2, check for updates from the tray. Install the v1.1.4 compatibility update, then choose **Continue upgrading to pocketAI** after restart. The updater checks for unsent drafts before installation.

Before running an installer manually, choose **Exit** from the tray menu. Uninstalling preserves settings and website sign-in data. The ZIP uses the same user data directory as the installed application; moving the extracted folder does not move those data.

The current package starts with `pocketAI.exe`. An older install may still contain `DeepSeekFloat.exe` or `DeepSeek.exe` in its own folder; leave those files in place. Sign-in data from `cloud.doitbenai.deepseekfloat` is migrated once on the first launch of this version.

## Getting started

The first visible launch offers a four-step introduction. You can skip it, or reopen it later from **Settings → 更多 (More) → 使用帮助 (Help)**. Startup in the background waits until you explicitly open the window. The introduction shows your current shortcut settings.

1. Click the client name in the title bar and choose DeepSeek, Doubao, Qianwen or Kimi. Sign in on each website when prompted. Reopening the app restores your last choice.
2. Press **Ctrl+Space** to open or minimize it. You can change the hide action to the tray in Settings.
3. Select text in another application and press **Ctrl+Shift+D**. Choose translation, a student-friendly explanation, or a question about the text; review the draft before sending.
4. The title bar has minimize, pin, and layout controls on the left; Settings and hide are on the right. Closing the window or pressing Alt+F4 hides it to the tray. Choose **退出 (Exit)** in the tray menu to quit.
5. If a shortcut conflicts with another application, click its field in Settings and press a new combination, then save. During recording, Esc cancels and Tab moves to the next control. Duplicate combinations and occupied shortcuts show explicit feedback.

The first open targets **900 × 1200 pixels** and fits smaller work areas at **3:4**. The frame holds its size while you drag it between displays. On release, it restores the destination display’s saved size with a short transition when Windows animations are enabled. A display without a saved size uses the current size and scales it down proportionally if needed. Dragging an edge updates the size for the current display. The reading layout starts at 752 × 720 DIP, and website zoom defaults to 90%. Double-click the title bar to enlarge or restore the window.

Selected-text import depends on the source application's accessibility support. It first uses Windows UI Automation and may fall back to copying and restoring the clipboard. Password fields, scanned images, empty selections, and input longer than 20,000 characters are not supported. If capture fails, copy the text and use **粘贴导入 (Import clipboard)** under **Settings → 更多 (More)**. Enable automatic selection in the **划词 (Selection)** tab. The popup starts disabled. When enabled, it uses read-only UI Automation by default. Optional clipboard compatibility attempts one copy when UI Automation cannot read the selection, then restores the original clipboard if it still holds that copy.

### Persistent chat modes

In any of the four clients, use the title bar to choose regular chat, translation, explanation, questions, polishing, or summarization. Regular chat sends your text as typed. Task modes show their instructions in the draft for review before sending. Switching modes preserves your material, and the choice is remembered locally.

Open **Settings → 聊天模式 (Chat modes)** to edit built-in instructions, restore defaults, or add up to ten custom modes. Names allow up to 16 UTF-16 units and instructions up to 2,000. Deleting the active custom mode returns to regular chat.

Empty drafts stay empty, IME composition is preserved, and selected-text requests remain one-time actions without an extra persistent-mode prefix. Edited instructions remain intact; clearing the composer starts a fresh message using the selected mode. See the [mode notes](docs/chat-modes.md) for implementation and verification boundaries.

### Selection popup and shortcuts

- Pin up to four modes in **聊天模式 (Chat modes)** for the selection popup. From the expanded popup, continue with the draft or a recognized conversation in the main window.
- Use **Ctrl+1–4** for DeepSeek, Doubao, Qianwen and Kimi, or **Ctrl+Tab** to cycle. The client menu can copy an unsent text draft to the next empty composer while retaining the source draft.
- Use **Ctrl+N** to open a new conversation once the current draft and attachments are clear. Record a shortcut for screenshot questions in Settings, select an area on the pointer's screen, and check that the website attached the image. **Esc** cancels the picker.
- The title-bar mode menu offers local prompt snippets and 100%, 85% and 70% opacity. Manage custom snippets in **快捷指令 (Quick commands)**.

### Wake on the pointer's display

At wake time, use the display containing the pointer. Changing displays centers the chat in that display's working area; waking on the same display keeps its last position and size. A visible chat on another display moves over instead of toggling closed. On the same display, the shortcut retains its existing hide/minimize behavior. Capture snapshots the target before waiting for selected text; tray opening and existing-instance activation use the same positioning rules.

Moving the pointer alone does not move the chat. With settings open, the saved wake shortcut hides and restores the main/settings group while preserving the page, draft, focus and selection. Shortcut recording temporarily pauses global keys. Tab finishes and Esc cancels. Settings, feedback, help and login/link windows initially center on their owner. Waking on a different display preserves pin and maximized state, drafts and chat mode. The compact preset fits the target work area at 3:4, while reading and custom sizes follow the target DPI. Returning to a previously used display centers the window again. See the [wake verification notes](docs/testing/2026-10-13-wake-placement.md).

## Data and privacy

- Uses a dedicated WebView2 profile without copying your regular browser's cookies, passwords, or sign-in data.
- Each website runs in its own persistent profile within one shared WebView2 browser process. Tray-only startup defers website loading until the first wake. Switching releases idle pages and suspends pages with drafts.
- The window lowers the website's memory target when it loses focus. A quick hide keeps the page ready. After a minute in the tray or minimized, an untouched chat home page can unload while its tab keeps its session. Conversations, drafts and sign-in flows stay live.
- Reads selected text on capture, clipboard import, or a selection gesture after you enable the popup. Captured text is not written to application logs; sending the website draft is your decision.
- Includes no project-operated telemetry or analytics service. The embedded website and Microsoft runtime remain subject to their providers' policies.
- Stores user data in `%APPDATA%\cloud.doitbenai.deepseek-reflex`. New installations default to `%LOCALAPPDATA%\Programs\pocketAI`. In-place upgrades reuse the existing entry path and website sessions.

## Build from source

Use **PowerShell 7** at the repository root:

```powershell
git clone https://github.com/DOIT-Ben/pocketAI.git
cd pocketAI
pwsh -NoProfile -File .\webview-host\build.ps1
```

The first build extracts the required files from the pinned official NuGet package `Microsoft.Web.WebView2 1.0.4258.31`. Add `-Offline` once the SDK is cached. The build uses the local .NET Framework C# 5 compiler and targets x64. Rust, Tauri, npm, and an API key are not required.

```powershell
# Install a development build without launching it, then open the application
pwsh -NoProfile -File .\install.ps1 -NoLaunch
pwsh -NoProfile -File .\start.ps1

# Build the installer, ZIP, and checksum files; requires NSIS 3
pwsh -NoProfile -File .\packaging\build-release.ps1
```

Use `-MakeNsisPath <path-to-makensis.exe>` to select the [NSIS](https://nsis.sourceforge.io/Download) compiler and `-OutputDirectory <path>` to choose the release directory. The default `release/` directory is ignored by Git. Both installation methods preserve user data. The development installer backs up managed files before replacing them.

`VERSION` is the version source for assemblies and packages; the application manifest must match it.

## Tests and project layout

```powershell
# Node.js is required only for the simulated input-focus tests
pwsh -NoProfile -File .\webview-host\tests\run-tests.ps1
```

Tests cover settings persistence, shortcut conflict rollback, native window geometry and hit testing, corner synchronization, settings animations, tray behavior, and GDI resource counts. They use test-owned windows and isolated preferences without loading the website or reading an existing account. Focus tests use a simulated DOM; physical shortcuts, cross-application capture, and website sign-in require real usage checks. See the [test notes](webview-host/tests/README.md) (Chinese).

```text
webview-host/     C# / WinForms / WebView2 source, application icon, build and tests
packaging/        Installer definition, release build and quick-start notes
docs/assets/     Original logo and application screenshots
docs/adr/        Edge docking and custom command decisions and independent review
docs/design/     Standalone interaction preview
docs/branding.md Logo notes (Chinese)
.github/         Public build workflow
VERSION          Release version
LICENSE          MIT
```

Issues and pull requests are welcome. See the [contributing guide](CONTRIBUTING.md) (Chinese). Confirmed findings and unverified candidates are tracked in the [bug registry](https://github.com/DOIT-Ben/pocketAI/tree/main/docs/bug-records) (Chinese); recording an issue does not mean it has been fixed.

<details>
<summary>What's next: edge docking and custom commands</summary>

In Settings, turn on edge docking and drag the window to an edge to tuck it away. Add your own selected-text commands under **Quick commands**, then run them from **More commands** in the selection bar. The [interaction preview](docs/design/0001-reflex/README.md) shows the original layout with the current pocketAI mark. See [ADR-0001](docs/adr/0001-edge-dock-and-custom-prompts.md) and its [review](docs/adr/0001-review.md) for the design and implementation history.

</details>

## License

This project uses the [MIT License](LICENSE). Keep the license and copyright notice when distributing it.

Third-party components retain their own licenses and accompanying notices. The DeepSeek website, service, and trademarks are not covered by this project's MIT license. See [third-party notices](THIRD-PARTY-NOTICES.md) and [branding notes](docs/branding.md).

<details>
<summary>A small note on how this window came about</summary>

I used to turn to Doubao for quick questions. After it introduced [paid services](https://www.doubao.com/legal/ey01), I started using DeepSeek more often: I liked its quick everyday answers and the option to switch to [deeper thinking](https://www.deepseek.com/news/deepseek-v3-1/) for more complex questions. This little window grew out of that habit: open it when a question comes up, tuck it away when you're done, and spend less time switching between windows.

</details>
