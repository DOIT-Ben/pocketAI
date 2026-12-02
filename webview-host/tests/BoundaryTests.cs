using System;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.Serialization.Json;
using System.Text;
using System.Windows.Forms;
using Microsoft.Web.WebView2.Core;
namespace DeepSeekFloat {
 internal static class BoundaryTests {
  static readonly BindingFlags Flags=BindingFlags.Instance|BindingFlags.NonPublic;
  static string root;static int passed;
  static void Check(bool value,string name){if(!value)throw new Exception(name);passed++;Console.WriteLine("PASS "+name);}
  static object Field(object value,string name){return value.GetType().GetField(name,Flags).GetValue(value);}
  static void Set(object value,string name,object data){value.GetType().GetField(name,Flags).SetValue(value,data);}
  static object Call(object value,string name,params object[] args){return value.GetType().GetMethod(name,Flags).Invoke(value,args);}
  static void Export(string name,string value){using(var stream=new MemoryStream()){new DataContractJsonSerializer(typeof(string)).WriteObject(stream,value);File.WriteAllText(Path.Combine(root,name),Encoding.UTF8.GetString(stream.ToArray()));}}
  static ChatWindow Window(bool hide) {
   var settings=WindowSettings.Defaults();settings.ToggleKeys=(int)(Keys.Control|Keys.Alt|Keys.Shift|Keys.F23);settings.CaptureKeys=(int)(Keys.Control|Keys.Alt|Keys.Shift|Keys.F24);settings.HideToTrayOnToggle=hide;settings.Save();GettingStarted.Acknowledge();
   var window=new ChatWindow(new[]{"--background"});Set(window,"initializing",true);Set(window,"allowShow",true);
   window.Text="DeepSeek-Reflex isolated boundary fixture";window.Show();Application.DoEvents();return window;
  }
  static void Close(ChatWindow window){Set(window,"quitting",true);window.Close();Application.DoEvents();}
  static void Modal(bool hide,bool help) {
   using(var window=Window(hide))using(var timer=new Timer{Interval=30}) {
    bool fired=false;int ticks=0;
    timer.Tick+=delegate {
     var dialog=window.OwnedForms.FirstOrDefault(f=>help?f is GettingStartedDialog:f is SettingsDialog);
     if(dialog!=null&&!fired){
      fired=true;Call(window,"ToggleWindow");Application.DoEvents();
      if(help)Check(window.Visible&&window.WindowState==FormWindowState.Normal&&dialog.Visible,"modal tray click focuses the help panel: hide="+hide);
      else {Check(!dialog.Visible&&(hide?!window.Visible:window.WindowState==FormWindowState.Minimized),"toggle suspends the settings window group: hide="+hide);Call(window,"ToggleWindow");Application.DoEvents();Check(window.Visible&&dialog.Visible,"toggle restores the settings window group");}
      window.WindowState=FormWindowState.Minimized;Call(window,"ShowChat");Application.DoEvents();
      Check(window.Visible&&window.WindowState==FormWindowState.Normal&&dialog.Visible,"explicit wake restores modal and owner");
      dialog.DialogResult=DialogResult.Cancel;dialog.Close();timer.Stop();
     }else if(++ticks>80){timer.Stop();if(dialog!=null)dialog.Close();throw new Exception("Modal timed out");}
    };
    timer.Start();Call(window,help?"ShowHelp":"ShowSettings");for(int wait=0;wait<100&&!fired;wait++){Application.DoEvents();System.Threading.Thread.Sleep(10);}timer.Stop();Check(fired,"owned panel test executed");
    Close(window);
   }
  }
  static void WindowStates() {
   foreach(bool hide in new[]{false,true})using(var window=Window(hide)){
    window.WindowState=FormWindowState.Maximized;Application.DoEvents();Call(window,"ToggleWindow");Call(window,"ShowChat");Application.DoEvents();
    Check(window.Visible&&window.WindowState==FormWindowState.Maximized,"wake preserves maximized state: hide="+hide);
    window.WindowState=FormWindowState.Normal;Call(window,"ToggleWindow");Call(window,"ShowChat");
    Check(window.WindowState==FormWindowState.Normal,"wake preserves normal state");
    Close(window);
   }
  }
  static void SaveDenied() {
   using(var window=Window(false)) {
    var original=(WindowSettings)Field(window,"settings");var next=original.Clone();next.ToggleKeys=(int)(Keys.Control|Keys.Alt|Keys.Shift|Keys.F20);
    original.Save();
    using(var locked=File.Open(Path.Combine(root,"window-settings.json"),FileMode.Open,FileAccess.Read,FileShare.Read)){
     string error=(string)Call(window,"ApplySettings",next);var keys=(HotkeyBindings)Field(window,"hotkeys");
     Check(error!=null&&keys.ToggleKeys==original.ToggleKeys&&keys.ToggleRegistered&&WindowSettings.Load().ToggleKeys==original.ToggleKeys,"access-denied save rolls back actual binding and disk settings");
    }
    Close(window);
   }
  }
  static void Accessibility() {
   using(var shell=new Form())using(var custom=new PanelSwitch("Boundary switch")){
    custom.Bounds=new Rectangle(10,10,280,32);shell.Controls.Add(custom);shell.Show();Application.DoEvents();
    foreach(bool value in new[]{true,false}){
     custom.Checked=value;Application.DoEvents();
     Check(((custom.AccessibilityObject.State&AccessibleStates.Checked)!=0)==value,"MSAA checked state matches "+value);
     var element=System.Windows.Automation.AutomationElement.FromHandle(custom.Handle);object pattern;
     Check(element.TryGetCurrentPattern(System.Windows.Automation.TogglePattern.Pattern,out pattern),"UIA exposes TogglePattern");
     Check(((System.Windows.Automation.TogglePattern)pattern).Current.ToggleState==(value?System.Windows.Automation.ToggleState.On:System.Windows.Automation.ToggleState.Off),"UIA switch matches "+value);
    }
    custom.AccessibilityObject.DoDefaultAction();Check(custom.Checked,"accessible default action toggles");
    shell.Close();
   }
  }
  static void CompactStartup() {
   var boundsFile=Path.Combine(root,"webview-bounds.txt");
   var settingsFile=Path.Combine(root,"window-settings.json");
   var priorBounds=File.Exists(boundsFile)?File.ReadAllBytes(boundsFile):null;
   var priorSettings=File.Exists(settingsFile)?File.ReadAllBytes(settingsFile):null;
   try{
    File.Delete(boundsFile);
    var settings=WindowSettings.Defaults();
    settings.ToggleKeys=(int)(Keys.Control|Keys.Alt|Keys.Shift|Keys.F23);
    settings.CaptureKeys=(int)(Keys.Control|Keys.Alt|Keys.Shift|Keys.F24);
    settings.Save();GettingStarted.Acknowledge();
    using(var fresh=new ChatWindow(new[]{"--background"})){
     var area=Screen.FromRectangle(fresh.Bounds).WorkingArea;
     var expected=WindowModes.CompactSize(area.Size);
     Check(fresh.Size==expected&&area.Contains(fresh.Bounds),"a fresh native main window starts at the fitted 3:4 size");
     fresh.ApplyDpi(3f,new Rectangle(fresh.Location,new Size(1476,2196)));
     Check(fresh.Size==expected&&area.Contains(fresh.Bounds),"300 percent DPI cannot enlarge a new portrait window past the fitted size");
    }
    var workArea=Screen.PrimaryScreen.WorkingArea;
    Preferences.Write("webview-bounds.txt",string.Join(",",workArea.Left,workArea.Top,718,1078));
    settings.Mode="compact";settings.Save();
    using(var upgraded=new ChatWindow(new[]{"--background"})){
     var area=Screen.FromRectangle(upgraded.Bounds).WorkingArea;
     var compactSize=WindowModes.CompactSize(area.Size);
     Check(upgraded.Size==compactSize&&area.Contains(upgraded.Bounds),"upgrading a saved 718 by 1078 compact window reapplies the 3:4 preset");
     var fields=File.ReadAllText(boundsFile).Split(',');
     Check(fields[2]==upgraded.Width.ToString()&&fields[3]==upgraded.Height.ToString(),"the effective compact dimensions replace the old preset in saved bounds");
     Set(upgraded,"initializing",true);Set(upgraded,"allowShow",true);
     upgraded.Show();Application.DoEvents();
     var sizeButton=(ChromeButton)Field(upgraded,"mode");
     var readingSize=WindowModes.Calculate("reading",upgraded.Bounds,area,(float)Field(upgraded,"dpiScale")).Size;
     Check(sizeButton.CanSelect,"the native title bar size button can receive clicks");
     sizeButton.PerformClick();Application.DoEvents();
     Check(upgraded.Size==readingSize&&WindowSettings.Load().Mode=="reading","the title bar still switches to the reading preset");
     sizeButton.PerformClick();Application.DoEvents();
     Check(upgraded.Size==compactSize&&area.Contains(upgraded.Bounds)&&WindowSettings.Load().Mode=="compact","the title bar returns to the fitted 3:4 compact window");
     upgraded.ApplyDpi(3f,new Rectangle(upgraded.Location,new Size(1350,1800)));Application.DoEvents();
     Check(upgraded.Size==compactSize&&area.Contains(upgraded.Bounds),"the compact window keeps its physical size when DPI changes");
     Close(upgraded);
    }
   }finally{
    if(priorBounds==null)File.Delete(boundsFile);else File.WriteAllBytes(boundsFile,priorBounds);
    if(priorSettings==null)File.Delete(settingsFile);else File.WriteAllBytes(settingsFile,priorSettings);
   }
  }
  static void DpiAndSmallGuide() {
   CompactStartup();
   using(var window=Window(false)){
    var smooth=(SmoothFrame)Field(window,"smoothFrame");var before=window.Bounds;
    window.ApplyDpi(1.5f,new Rectangle(before.Location,new Size(720,930)));Application.DoEvents();
    Check((float)Field(window,"dpiScale")==1.5f&&smooth.Ready&&smooth.Aligned,"chat DPI transition rebuilds aligned corners");
    int uploads=smooth.UploadCount;window.ApplyDpi(1.5f,window.Bounds);
    Check(smooth.UploadCount==uploads,"same DPI does not reupload corner pixels");
    var rect=new Native.RECT{left=-720,top=40,right=0,bottom=970};
    var pointer=System.Runtime.InteropServices.Marshal.AllocHGlobal(System.Runtime.InteropServices.Marshal.SizeOf(typeof(Native.RECT)));
    try{
     System.Runtime.InteropServices.Marshal.StructureToPtr(rect,pointer,false);
     // Stabilize on the destination monitor first. A synthetic 150% message
     // must not race a real 200% monitor transition caused by the same move.
     var suggested=WindowDpi.Suggested(pointer);
     window.Bounds=suggested;Application.DoEvents();
     window.ApplyDpi(WindowDpi.Scale(window),suggested);Application.DoEvents();
     Native.SendMessage(window.Handle,0x2e0,new IntPtr(144|(144<<16)),pointer);Application.DoEvents();
     Console.WriteLine("DPI message evidence: bounds="+window.Bounds+" scale="+Field(window,"dpiScale")+" aligned="+smooth.Aligned);
     Check(window.Left==rect.left&&window.Top==rect.top&&(float)Field(window,"dpiScale")==1.5f&&smooth.Aligned,"stabilized synthetic DPI message applies 150 percent and the negative origin");
     Check(window.Width==rect.right-rect.left&&window.Height==rect.bottom-rect.top,"stabilized synthetic DPI message applies the exact suggested dimensions");
    }finally{System.Runtime.InteropServices.Marshal.FreeHGlobal(pointer);}
    window.ApplyDpi(1,before);Application.DoEvents();Check(smooth.Aligned,"chat DPI round trip remains aligned");Close(window);
   }
   using(var dialog=new SettingsDialog(WindowSettings.Defaults(),delegate{return null;})){
    dialog.Show();dialog.ApplyDpi(1.5f,new Rectangle(40,40,660,900));Application.DoEvents();
    Check(((SmoothFrame)Field(dialog,"smoothFrame")).Aligned,"settings DPI transition keeps corners aligned");dialog.Close();
   }
   using(var guide=new GettingStartedDialog(WindowSettings.Defaults())){
    guide.Show();guide.ClientSize=new Size(400,330);Application.DoEvents();
    var next=(PanelButton)Field(guide,"next");var close=(ChromeButton)Field(guide,"close");
    Check(next.Bottom<=guide.ClientSize.Height&&close.Bottom<=guide.ClientSize.Height,"short guide keeps fixed footer reachable");
    var viewport=(ScrollViewport)Field(guide,"viewport");Check(viewport.CanScroll&&viewport.Content.VerticalScroll.Visible,"short guide content scrolls");
    guide.ApplyDpi(1.5f,new Rectangle(40,40,600,650));Application.DoEvents();
    Check(((SmoothFrame)Field(guide,"smoothFrame")).Aligned,"guide DPI transition keeps corners aligned");guide.Close();
   }
   using(var popup=new PopupWindow(new Uri("https://example.com"))){
    popup.Show();Application.DoEvents();Check(popup.FormBorderStyle==FormBorderStyle.None&&((SmoothFrame)Field(popup,"smoothFrame")).Aligned,"popup shares native rounded frame");
    Check(((Label)Field(popup,"origin")).Text=="example.com","popup presents page domain");
    popup.ApplyDpi(1.5f,new Rectangle(40,40,660,900));Application.DoEvents();Check(((SmoothFrame)Field(popup,"smoothFrame")).Aligned,"popup DPI transition");
    popup.Close();Check(popup.Browser.IsDisposed,"popup close disposes WebView");
   }
  }
  static void Core() {
   var roomyArea=new Rectangle(0,0,3840,2160);
   var oldSmallWindow=new Rectangle(400,60,718,1078);
   foreach(float scale in new[]{1f,1.75f,2f,3f}) {
    var restored=WindowModes.Calculate("compact",oldSmallWindow,roomyArea,scale);
    Check(restored.Size==new Size(900,1200)&&roomyArea.Contains(restored),"returning to compact uses 900 by 1200 pixels at DPI "+scale+"; got "+restored.Size);
   }
   var shortArea=new Rectangle(-1920,40,1920,1039);
   var narrowArea=new Rectangle(120,60,701,1600);
   var shortCompact=WindowModes.Calculate("compact",oldSmallWindow,shortArea,1.75f);
   var narrowCompact=WindowModes.Calculate("compact",oldSmallWindow,narrowArea,2f);
   Check(shortCompact.Size==new Size(777,1036)&&shortArea.Contains(shortCompact),"short negative-coordinate working area fits a 3:4 compact window");
   Check(narrowCompact.Size==new Size(699,932)&&narrowArea.Contains(narrowCompact),"narrow working area fits a 3:4 compact window");
   var screenArea=Screen.PrimaryScreen.WorkingArea;
   int units=Math.Min(300,Math.Min(screenArea.Width/3,screenArea.Height/4));
   var expectedDefault=new Size(3*units,4*units);
   bool useDefault;
   var defaultBounds=Preferences.Bounds(1.5f,screenArea,out useDefault);
   Check(useDefault&&defaultBounds.Size==expectedDefault&&screenArea.Contains(defaultBounds),"fresh main window uses the fitted 900 by 1200 pixel default");
   var freshShort=Preferences.Bounds(1.75f,shortArea,out useDefault);
   Check(useDefault&&freshShort.Size==shortCompact.Size&&shortArea.Contains(freshShort),"first open and the compact button use the same 3:4 size on a short screen");
   var freshNarrow=Preferences.Bounds(2f,narrowArea,out useDefault);
   Check(useDefault&&freshNarrow.Size==narrowCompact.Size&&narrowArea.Contains(freshNarrow),"first open and the compact button use the same 3:4 size on a narrow screen");
   var savedBounds=new Rectangle(screenArea.Left,screenArea.Top,Math.Min(680,screenArea.Width),Math.Min(800,screenArea.Height));
   var boundsFile=Path.Combine(root,"webview-bounds.txt");
   try {
    File.WriteAllText(boundsFile,string.Join(",",savedBounds.X,savedBounds.Y,savedBounds.Width,savedBounds.Height));
    Check(Preferences.Bounds(1f,screenArea,out useDefault)==savedBounds&&!useDefault,"an existing custom window keeps its saved size and placement");
   } finally {File.Delete(boundsFile);}
   Check(BrowserRecovery.For(CoreWebView2ProcessFailedKind.BrowserProcessExited)==RecoveryAction.Recreate,"browser exit requires recreation");
   Check(BrowserRecovery.For(CoreWebView2ProcessFailedKind.RenderProcessExited)==RecoveryAction.Reload,"renderer exit permits reload");
   Check(BrowserRecovery.For(CoreWebView2ProcessFailedKind.RenderProcessUnresponsive)==RecoveryAction.Reload,"unresponsive renderer offers reload");
   Check(BrowserRecovery.For(CoreWebView2ProcessFailedKind.GpuProcessExited)==RecoveryAction.Ignore,"GPU auto recovery has no blocking overlay");
   Check(BrowserRecovery.For(CoreWebView2ProcessFailedKind.UtilityProcessExited)==RecoveryAction.Ignore,"utility auto recovery has no blocking overlay");
   Check(Preferences.IsStorageFailure(new UnauthorizedAccessException())&&Preferences.IsStorageFailure(new IOException())&&!Preferences.IsStorageFailure(new InvalidOperationException()),"storage exception classification");
   Check(NavigationPolicy.AllowMainFrame(new Uri("about:blank"))&&NavigationPolicy.AllowMainFrame(new Uri("https://chat.deepseek.com/"))&&NavigationPolicy.AllowMainFrame(new Uri("https://chat.deepseek.com/a/b?q=1"))&&NavigationPolicy.AllowMainFrame(new Uri("https://platform.deepseek.com/")),"pinned chat and DeepSeek hosts stay in the main frame");
   Check(!NavigationPolicy.AllowMainFrame(new Uri("https://example.com/"))&&!NavigationPolicy.AllowMainFrame(new Uri("https://chat.deepseek.com.evil.com/"))&&!NavigationPolicy.AllowMainFrame(new Uri("http://chat.deepseek.com/"))&&!NavigationPolicy.AllowMainFrame(new Uri("about:srcdoc")),"foreign, lookalike, plain http and other about urls leave the main frame");
   Check(NavigationPolicy.ShowHostChip(new Uri("https://platform.deepseek.com/"))&&!NavigationPolicy.ShowHostChip(new Uri("https://chat.deepseek.com/a"))&&NavigationPolicy.DisplayHost(new Uri("https://platform.deepseek.com/"))=="platform.deepseek.com","host chip appears only off the pinned chat host");
   var settings=WindowSettings.Defaults();settings.Save();Check(WindowSettings.Load().ToggleKeys==settings.ToggleKeys,"isolated preferences round trip");
   Check(HotkeyBindings.Validate(settings.ToggleKeys,settings.ToggleKeys)!=null,"shortcut collision validation");
   Check(settings.ChatMode=="normal","new settings default to ordinary conversation");
   Check(settings.AutomaticSelection==false&&!settings.SelectionClipboardFallback,"fresh settings keep both selection options off");
   var legacy=settings.Clone();legacy.AutomaticSelection=null;legacy.Save();
   Preferences.Write("selection-popup-disabled.json","false");
   var migrated=WindowSettings.Load();
   Check(migrated.AutomaticSelection==true&&!migrated.SelectionClipboardFallback,"older opt-in enables UI Automation only");
   migrated.AutomaticSelection=false;migrated.SelectionClipboardFallback=true;migrated.Save();
   var savedSelection=WindowSettings.Load();
   Check(savedSelection.AutomaticSelection==false&&savedSelection.SelectionClipboardFallback
     &&Preferences.ReadText("selection-popup-disabled.json")=="false","explicit general settings override the old opt-in without rewriting it");
   Check(settings.ScreenshotKeys==0&&settings.OpacityPercent==100,"old settings stay opaque with no screenshot shortcut");
   var screenshotKey=(int)(Keys.Control|Keys.Shift|Keys.F18);
   var appearance=savedSelection.Clone();appearance.ScreenshotKeys=screenshotKey;appearance.OpacityPercent=70;appearance.Save();
   Check(WindowSettings.Load().ScreenshotKeys==screenshotKey&&WindowSettings.Load().OpacityPercent==70,"screenshot binding and transparency persist");
   appearance.ScreenshotKeys=appearance.CaptureKeys;appearance.OpacityPercent=20;appearance.Save();
   Check(WindowSettings.Load().ScreenshotKeys==0&&WindowSettings.Load().OpacityPercent==100
     &&WindowSettings.Load().CaptureKeys==appearance.CaptureKeys,"invalid new settings preserve legacy hotkeys");
   Check(HotkeyBindings.Validate(settings.ToggleKeys,settings.CaptureKeys,(int)(Keys.Control|Keys.N))!=null,"global screenshot cannot shadow new-conversation");
   var cropped=ScreenshotOverlay.SelectionBounds(new Point(75,85),new Point(-10,120),new Size(100,100));
   Check(cropped==new Rectangle(0,85,75,15),"reverse screenshot drag clamps to its monitor");
   settings.ChatMode="translate";settings.Save();Check(WindowSettings.Load().ChatMode=="translate","chat mode persists separately from window size");
   settings.ChatMode="future-unknown";settings.Save();Check(WindowSettings.Load().ChatMode=="normal"&&WindowSettings.Load().ToggleKeys==settings.ToggleKeys,"unknown mode falls back without resetting other settings");
   settings.ChatMode=null;settings.Save();Check(WindowSettings.Load().ChatMode=="normal","legacy missing mode uses ordinary conversation");
   foreach(var definition in ChatModes.All)Export("chat-mode-"+definition.Id+".json",ChatModeInjector.Script(definition.Id));
   Export("chat-mode-copy.json",ChatModeInjector.ExpectOneShotScript("COPIED ONE SHOT"));
   // Overridden builtin wording and a custom mode must reach the injector
   // catalog exactly like builtins do; reset afterwards so later bridge
   // assertions keep seeing factory wording.
   var overrides=new ModeCatalog.Catalog();
   overrides.Overrides["translate"]="请逐句精翻以下材料，只输出译文。";
   overrides.Custom.Add(new CustomChatMode{Id="m-boundary",Name="边界模式",Instruction="边界指令。"});

   ChatModes.Apply(overrides);
   string overridden=ChatModeInjector.Script("translate"),customMode=ChatModeInjector.Script("m-boundary");
   Check(overridden.Contains("请逐句精翻以下材料")&&!overridden.Contains("中文译为英文"),"overridden instruction replaces the builtin wording in the injector catalog");
   Check(customMode.Contains("边界指令。")&&customMode.Contains("m-boundary"),"custom modes join the injector catalog under their own id");
   Export("chat-mode-override.json",overridden);
   Export("chat-mode-custom.json",customMode);
   var pins=new ModeCatalog.Catalog();
   pins.Custom.Add(new CustomChatMode{Id="m-pinned",Name="置顶测试",Instruction="置顶动作。"});
   pins.QuickModes.Insert(0,"m-pinned");pins.QuickModes.Add("normal");pins.QuickModes.Add("translate");
   Check(ModeCatalog.Save(pins)==null,"save quick actions together with the mode catalog");
   ChatModes.Apply(ModeCatalog.Load());
   Check(ChatModes.Quick.Select(m=>m.Id).SequenceEqual(new[]{"m-pinned","translate","explain","question"}),"quick actions preserve order, custom mode, and four-item cap");
   ChatModes.Reset();
   Check(ChatClient.All.All(c=>c.SupportsModes),"all four providers expose persistent modes");
   Check(ChatClient.DeepSeek.Continuation("https://chat.deepseek.com/a/chat/s/123?state=private").AbsoluteUri=="https://chat.deepseek.com/a/chat/s/123"
     &&ChatClient.DeepSeek.Continuation("https://chat.deepseek.com.evil.test/a/chat/s/123")==null
     &&ChatClient.DeepSeek.Continuation("https://chat.deepseek.com/")==null,"quick continuation admits only a pinned conversation path");
   foreach(var client in ChatClient.All) {
    Export("composer-"+client.Id+"-focus.json",ComposerFocus.ScriptFor(client));
    Export("composer-"+client.Id+"-draft.json",ComposerScripts.DraftScript(client));
    Export("composer-"+client.Id+"-image-watch.json",ComposerScripts.WatchNativeImagePaste(client,"fixture-token"));
    Export("composer-"+client.Id+"-image-state.json",ComposerScripts.NativeImagePasteState(client,"fixture-token"));
    Export("composer-"+client.Id+"-new.json",ComposerScripts.NewChat(client));
    Export("composer-"+client.Id+"-snippet.json",ComposerScripts.InsertSnippet(client,"[片段]"));
    Export("composer-"+client.Id+"-image.json",ComposerScripts.PasteImage(client,"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jxioAAAAASUVORK5CYII="));
    Export("composer-"+client.Id+"-normal.json",ChatModeInjector.Script("normal",client));
    Export("composer-"+client.Id+"-translate.json",ChatModeInjector.Script("translate",client));
    Export("composer-"+client.Id+"-explain.json",ChatModeInjector.Script("explain",client));
    Export("composer-"+client.Id+"-insert.json","("+client.OriginCheck+"?"+PromptInserter.Script("已转入草稿",null,client)+":'wrong-host')");
   }
   Export("prompt-first.json",PromptInserter.Script("PRIOR REQUEST",null));Export("prompt-second.json",PromptInserter.Script("NEXT REQUEST","PRIOR REQUEST"));Export("focus-script.json",ComposerFocus.Script);
  }
  static void Wait(System.Threading.Tasks.Task task){
   var watch=System.Diagnostics.Stopwatch.StartNew();
   while(!task.IsCompleted&&watch.ElapsedMilliseconds<15000){Application.DoEvents();System.Threading.Thread.Sleep(10);}
   if(!task.IsCompleted)throw new Exception("Isolated WebView operation timed out");
   task.GetAwaiter().GetResult();
  }
  // Async WebView work requires the same STA message loop/context as Application.Run in production.
  // DoEvents alone can restore a base SynchronizationContext after a temporary form closes.
  static void RunDesktop(Action checks){
   Exception failure=null;
   using(var dispatcher=new Control()){
    var handle=dispatcher.Handle;
    dispatcher.BeginInvoke(new Action(delegate{
     try{checks();}catch(Exception error){failure=error;}
     finally{Application.ExitThread();}
    }));
    Application.Run();
   }
   if(failure!=null)System.Runtime.ExceptionServices.ExceptionDispatchInfo.Capture(failure).Throw();
  }
  static void BlockNetwork(Microsoft.Web.WebView2.WinForms.WebView2 view){
   view.CoreWebView2InitializationCompleted+=delegate{if(!view.IsDisposed&&view.CoreWebView2!=null)view.CoreWebView2.NavigationStarting+=delegate(object sender,CoreWebView2NavigationStartingEventArgs args){if(args.Uri!="about:blank")args.Cancel=true;};};
  }
  static void BrowserLifecycle(){
   using(var window=Window(false)){
    // Every newly created control blocks external navigation before host wiring.
    window.ControlAdded+=delegate(object sender,ControlEventArgs args){var view=args.Control as Microsoft.Web.WebView2.WinForms.WebView2;if(view!=null)BlockNetwork(view);};
    var before=(Microsoft.Web.WebView2.WinForms.WebView2)Field(window,"browser");BlockNetwork(before);Set(window,"initializing",false);
    Wait((System.Threading.Tasks.Task)Call(window,"InitializeBrowser"));Application.DoEvents();
    Check(before.CoreWebView2!=null,"isolated main browser initializes without website navigation");
    var environment=(CoreWebView2Environment)Field(window,"environment");
    Check(environment.UserDataFolder.StartsWith(root,StringComparison.OrdinalIgnoreCase),"fault injection owns its unique temporary profile");
    // Kill only the browser PID obtained from this isolated control/environment.
    int pid=(int)before.CoreWebView2.BrowserProcessId;
    System.Diagnostics.Process.GetProcessById(pid).Kill();
    var watch=System.Diagnostics.Stopwatch.StartNew();
    while(!(bool)Field(window,"browserExited")&&watch.ElapsedMilliseconds<10000){Application.DoEvents();System.Threading.Thread.Sleep(10);}
    Check((bool)Field(window,"browserExited")&&(bool)Field(window,"recreateBrowser"),"real isolated browser exit schedules controller recreation");
    Wait((System.Threading.Tasks.Task)Call(window,"InitializeBrowser"));Application.DoEvents();
    var after=(Microsoft.Web.WebView2.WinForms.WebView2)Field(window,"browser");
    Check(!Object.ReferenceEquals(before,after)&&before.IsDisposed&&after.CoreWebView2!=null,"retry creates a new functioning control after real process exit");
    Check(((CoreWebView2Environment)Field(window,"environment")).UserDataFolder==environment.UserDataFolder,"recovery retains the profile path");
    ((Label)Field(window,"status")).Hide();window.HandleProcessFailure(CoreWebView2ProcessFailedKind.GpuProcessExited);
    Check(!((Label)Field(window,"status")).Visible,"GPU recovery does not introduce a blocking status layer");
    Close(window);
   }
   var create=CoreWebView2Environment.CreateAsync(null,Path.Combine(root,"popup-cancel-profile"));Wait(create);
   using(var popup=new PopupWindow(new Uri("https://example.com"))){
    popup.Show();var initialization=popup.InitializeAsync(create.Result);popup.Close();Wait(initialization);
    Check(!initialization.Result&&popup.IsDisposed,"close during real WebView initialization is a quiet cancellation");
   }
  }
  static void ChatModeBrowser(){
   const string url="https://chat.deepseek.com/reflex-isolated-mode-check";
   const string html=@"<!doctype html><meta charset='utf-8'><textarea id='chat-input' placeholder='给 DeepSeek 发送消息'></textarea><button id='send'>发送</button><textarea id='edit-history'>HISTORY</textarea><script>
window.sent=[];const e=document.querySelector('#chat-input');
document.querySelector('#send').onclick=()=>{window.sent.push(e.value);e.value='';e.dispatchEvent(new Event('input',{bubbles:true}));};
e.onkeydown=event=>{if(event.key==='Enter'&&!event.shiftKey&&!event.isComposing)document.querySelector('#send').click();};
window.enter=text=>{e.value=text;e.dispatchEvent(new Event('input',{bubbles:true}));};
</script>";
   using(var shell=new Form())using(var view=new Microsoft.Web.WebView2.WinForms.WebView2{Dock=DockStyle.Fill}){
    shell.Controls.Add(view);shell.Show();
    var create=CoreWebView2Environment.CreateAsync(null,Path.Combine(root,"chat-mode-profile"));Wait(create);Wait(view.EnsureCoreWebView2Async(create.Result));
    var core=view.CoreWebView2;core.Settings.IsWebMessageEnabled=false;core.Settings.AreHostObjectsAllowed=false;
    core.NavigationStarting+=delegate(object sender,CoreWebView2NavigationStartingEventArgs args){if(args.Uri!=url)args.Cancel=true;};
    core.AddWebResourceRequestedFilter("*",CoreWebView2WebResourceContext.All);
    core.WebResourceRequested+=delegate(object sender,CoreWebView2WebResourceRequestedEventArgs args){args.Response=create.Result.CreateWebResourceResponse(new MemoryStream(Encoding.UTF8.GetBytes(args.Request.Uri==url?html:"blocked")),args.Request.Uri==url?200:403,"OK","Content-Type: text/html; charset=utf-8\r\nContent-Security-Policy: default-src 'none'; script-src 'unsafe-inline'");};
    var navigation=new System.Threading.Tasks.TaskCompletionSource<bool>();core.NavigationCompleted+=delegate(object sender,CoreWebView2NavigationCompletedEventArgs args){navigation.TrySetResult(args.IsSuccess);};core.Navigate(url);Wait(navigation.Task);Check(navigation.Task.Result,"real WebView composer fixture loads with all external requests intercepted");
    Func<string,string> run=delegate(string script){var task=core.ExecuteScriptAsync(script);Wait(task);return task.Result;};
    Check(run(ChatModeInjector.Script("translate"))=="\"ready\"","real WebView enables persistent mode without filling an empty composer");
    run("enter('hello');document.querySelector('#send').click();enter('world');document.querySelector('#chat-input').dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',bubbles:true}));");
    Check(run("sent.length===2&&sent.every(x=>x.startsWith('【当前模式：翻译模式】')&&x.includes('请翻译')&&x.split('待处理内容：').length===2)&&sent[0].endsWith('hello')&&sent[1].endsWith('world')")=="true","real WebView mouse and Enter submit consecutive messages with one prefix each");
    run("enter('keep my draft');");run(ChatModeInjector.Script("explain"));run(ChatModeInjector.Script("normal"));
    Check(run("document.querySelector('#chat-input').value==='keep my draft'&&document.querySelector('#edit-history').value==='HISTORY'")=="true","real WebView sends plain-chat material as typed after switching away from a task mode and does not mutate history editors");
    run(ChatModeInjector.Script("translate"));run("enter('');");
    Check(run(PromptInserter.Script("ONE SHOT SELECTION",null))=="\"ambiguous\"","one-shot fill still rejects an unrelated second visible editor");
    run("document.querySelector('#edit-history').hidden=true;");
    Check(run(PromptInserter.Script("ONE SHOT SELECTION",null))=="\"filled\"","real WebView one-shot fill bypasses the persistent prefix");
    Check(run("document.querySelector('#chat-input').value==='ONE SHOT SELECTION'")=="true","real WebView one-shot request stays unwrapped");
    shell.Close();
   }
   ChatModeHost(html);
  }
  static void ChatModeHost(string html){
   using(var window=Window(false)){
    var view=(Microsoft.Web.WebView2.WinForms.WebView2)Field(window,"browser");
    var navigation=new System.Threading.Tasks.TaskCompletionSource<bool>();
    view.CoreWebView2InitializationCompleted+=delegate{
     try{
     var core=view.CoreWebView2;core.NavigationStarting+=delegate(object sender,CoreWebView2NavigationStartingEventArgs args){if(args.Uri!="https://chat.deepseek.com/")args.Cancel=true;};
     core.AddWebResourceRequestedFilter("*",CoreWebView2WebResourceContext.All);
     core.WebResourceRequested+=delegate(object sender,CoreWebView2WebResourceRequestedEventArgs args){args.Response=core.Environment.CreateWebResourceResponse(new MemoryStream(Encoding.UTF8.GetBytes(html)),200,"OK","Content-Type: text/html; charset=utf-8\r\nContent-Security-Policy: default-src 'none'; script-src 'unsafe-inline'");};
     core.NavigationCompleted+=delegate(object sender,CoreWebView2NavigationCompletedEventArgs args){navigation.TrySetResult(args.IsSuccess);};
     }catch(Exception error){Console.WriteLine("Mode fixture initialization callback failed: "+error);throw;}
    };
    Check(System.Threading.Thread.CurrentThread.GetApartmentState()==System.Threading.ApartmentState.STA&&System.Threading.SynchronizationContext.Current is WindowsFormsSynchronizationContext,"production host fixture starts with the real WinForms STA synchronization context");
    Wait((System.Threading.Tasks.Task)Call(window,"SwitchChatMode","translate"));Set(window,"initializing",false);Wait((System.Threading.Tasks.Task)Call(window,"InitializeBrowser"));
    var defaultBackground=view.DefaultBackgroundColor;
    Check(defaultBackground.A==255&&defaultBackground.ToArgb()==PanelTheme.Back.ToArgb(),"unmodified production WebView keeps an opaque themed default background");
    Check(((Health)Field(window,"health")).initialized,"production host initializes before waiting for isolated navigation: "+((Health)Field(window,"health")).navigationError);
    Wait(navigation.Task);
    Func<string,string> run=delegate(string script){var task=view.CoreWebView2.ExecuteScriptAsync(script);Wait(task);return task.Result;};
    Check(navigation.Task.Result&&run("window.__deepSeekFloatChatMode.mode")=="\"translate\"","production host restores persisted chat mode when the document loads");
    run("enter('native host material');");Wait((System.Threading.Tasks.Task)Call(window,"SwitchChatMode","explain"));
    Check(run("document.querySelector('#chat-input').value.startsWith('【当前模式：解释模式】')&&document.querySelector('#chat-input').value.includes('请面向学生')&&document.querySelector('#chat-input').value.endsWith('native host material')")=="true","production mode selector replaces the visible prefix and retains draft material");
    Wait((System.Threading.Tasks.Task)Call(window,"SwitchChatMode","translate"));
    var material=new BridgeRequest{id=Guid.NewGuid().ToString("D"),mode="polish",text="DSH 自有测试文字"};
    Func<BridgeRequest,BridgeResult> stage=delegate(BridgeRequest input){var task=(System.Threading.Tasks.Task<BridgeResult>)Call(window,"StageFromBridge",input,System.Threading.CancellationToken.None);Wait(task);return task.Result;};
    run("document.querySelector('#edit-history').hidden=true;");
    Check(stage(material).Status=="draft"&&run("document.querySelector('#chat-input').value.endsWith('native host material')")=="true","bridge preserves a nonempty personal draft");
    run("enter('');");
    Set(window,"initializing",true);Check(stage(material).Status=="loading","bridge refuses to queue material while initialization is incomplete");Set(window,"initializing",false);
    Set(window,"settingsOpen",true);Check(stage(material).Status=="busy","bridge refuses mutation while a modal panel is open");Set(window,"settingsOpen",false);
    Check(stage(material).Status=="filled","bridge stages into an empty real WebView composer");
    string expected=ChatModes.Prefix(ChatModes.Find("polish"))+material.text;
    Check(run("document.querySelector('#chat-input').value==="+PromptInserter.Json(expected)+"&&sent.length===0")=="true","bridge applies exactly one requested prefix and never sends");
    Check(((WindowSettings)Field(window,"settings")).ChatMode=="translate"&&stage(material).Status=="draft","bridge preserves persistent mode and rejects replay over an existing tool draft");
    run("document.querySelector('#send').click();enter('after one-shot');");
    Check(run("document.querySelector('#chat-input').value.includes('请翻译')&&document.querySelector('#chat-input').value.endsWith('after one-shot')")=="true","persistent mode resumes on the next ordinary input after explicit fixture sending");
    run("sent=[];enter('');");
    material.mode="normal";material.text="\nNormal material with leading newline";
    Check(stage(material).Status=="filled"&&run("document.querySelector('#chat-input').value==="+PromptInserter.Json(material.text))=="true","normal-mode bridge keeps the leading-newline material raw without any header");
    run("enter('');enter('next after normal one-shot');");
    Check(run("document.querySelector('#chat-input').value.includes('请翻译')")=="true","clearing a leading-newline one-shot restores persistent mode");
    run("enter('');");
    var replyRequest=new BridgeRequest{id=Guid.NewGuid().ToString("D"),op="reply"};
    Func<BridgeRequest,BridgeResult> readReply=delegate(BridgeRequest input){var task=(System.Threading.Tasks.Task<BridgeResult>)Call(window,"ReadReplyFromBridge",System.Threading.CancellationToken.None);Wait(task);return task.Result;};
    run("var replyFixture=document.createElement('div');replyFixture.className='ds-markdown ds-markdown--block';replyFixture.innerText='隔离页回复正文';document.body.appendChild(replyFixture);");
    var replyResult=readReply(replyRequest);
    Check(replyResult.Status=="ok"&&replyResult.Text=="隔离页回复正文"&&run("sent.length===0")=="true","reply bridge reads the last fixture reply without focusing or sending");
    run("replyFixture.innerText='';");
    Check(readReply(replyRequest).Status=="empty","empty reply surface reports empty instead of fabricating text");
    run("replyFixture.remove();");
    Check(readReply(replyRequest).Status=="unsupported","absent reply surface degrades to unsupported");
    var transport=Environment.GetEnvironmentVariable("REFLEX_TEST_TRANSPORT_SCRIPT");
    if(!string.IsNullOrEmpty(transport)) {
     var work=System.Threading.Tasks.Task.Run(delegate{
      var start=new System.Diagnostics.ProcessStartInfo("node","\""+transport+"\" \""+System.Diagnostics.Process.GetCurrentProcess().MainModule.FileName+"\" \""+ReflexBridge.PipeName+"\""){UseShellExecute=false,CreateNoWindow=true,RedirectStandardOutput=true,RedirectStandardError=true};
      using(var child=System.Diagnostics.Process.Start(start)){
       var output=child.StandardOutput.ReadToEndAsync();var errors=child.StandardError.ReadToEndAsync();
       if(!child.WaitForExit(20000)){child.Kill();throw new Exception("Transport fixture timed out");}
       if(child.ExitCode!=0)throw new Exception("Transport fixture failed: "+errors.Result);return output.Result;
      }
     });Wait(work);Check(work.Result.Contains("PASS real HTTP stdin pipe transport"),"real HTTP host helper and authenticated pipe reach production WebView without clipboard");
     Check(run("document.querySelector('#chat-input').value.endsWith('transport fixture material')&&sent.length===0")=="true","transport result matches actual composer and no automatic submit");
    }
    run("enter('native host material');");
    var otherScreen=Screen.AllScreens.FirstOrDefault(s=>s.DeviceName!=Screen.FromHandle(window.Handle).DeviceName);
    if(otherScreen!=null){
     var area=otherScreen.WorkingArea;Call(window,"ShowChatAt",WakeTarget.At(new Point(area.Left+area.Width/2,area.Top+area.Height/2)));Application.DoEvents();
     Check(Object.ReferenceEquals(view,Field(window,"browser"))&&run("document.querySelector('#chat-input').value.endsWith('native host material')&&window.__deepSeekFloatChatMode.mode==='translate'")=="true","real WebView keeps its draft and selected chat mode during an actual cross-screen wake");
    }else Console.WriteLine("SKIP WebView draft across physical screens: only one connected display");
    var bar=(Panel)Field(window,"chrome");using(var bitmap=new Bitmap(bar.Width,bar.Height)){bar.DrawToBitmap(bitmap,bar.ClientRectangle);bitmap.Save(Path.Combine(root,"chat-mode-host-translate.png"));}
    navigation=new System.Threading.Tasks.TaskCompletionSource<bool>();view.CoreWebView2.Reload();Wait(navigation.Task);
    Check(navigation.Task.Result&&run("window.__deepSeekFloatChatMode.mode")=="\"translate\"","production host reapplies the chosen chat mode after reload");
    Wait((System.Threading.Tasks.Task)Call(window,"SwitchChatMode","normal"));run("enter('raw message');document.querySelector('#send').click();");
    Check(run("sent[0]==='raw message'")=="true","production ordinary mode sends the typed message untouched without any directive");Close(window);
   }
  }
  [STAThread] static int Main(string[] args){
   if(args.Length==1&&args[0]=="--reflex-bridge")return ReflexBridge.RunHelper();
   try{
    root=Path.GetFullPath(args[0]);Directory.CreateDirectory(root);typeof(Preferences).GetField("Root",BindingFlags.NonPublic|BindingFlags.Static).SetValue(null,root);
    Core();
    WakeTests.Core(Check);
    if(args.Contains("--core")){Console.WriteLine("SKIP native desktop acceptance in core-only run");}
    else{
     Application.EnableVisualStyles();
     RunDesktop(delegate{
      if(args.Contains("--dpi"))DpiAndSmallGuide();
      else if(args.Contains("--wake"))WakeTests.Desktop(Check,root);
      else if(args.Contains("--chat-mode"))ChatModeBrowser();
      else{Modal(false,false);Modal(true,false);Modal(false,true);Modal(true,true);WindowStates();SaveDenied();Accessibility();DpiAndSmallGuide();BrowserLifecycle();ChatModeBrowser();WakeTests.Desktop(Check,root);}
     });
    }
    Console.WriteLine("TOTAL "+passed+" boundary checks; isolated fixtures only");return 0;
   }catch(Exception e){Console.WriteLine(e);return 1;}
  }
 }
}
