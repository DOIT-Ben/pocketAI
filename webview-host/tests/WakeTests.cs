using System;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Threading.Tasks;
using System.Windows.Forms;
namespace DeepSeekFloat {
    internal static class WakeTests {
        private static readonly BindingFlags Flags=BindingFlags.Instance|BindingFlags.NonPublic;
        private static object Field(object value,string name){return value.GetType().GetField(name,Flags).GetValue(value);}
        private static void Set(object value,string name,object data){value.GetType().GetField(name,Flags).SetValue(value,data);}
        private static object Call(object value,string name,params object[] args){return value.GetType().GetMethod(name,Flags).Invoke(value,args);}
        private static void Pump(int milliseconds=150){var watch=System.Diagnostics.Stopwatch.StartNew();while(watch.ElapsedMilliseconds<milliseconds){Application.DoEvents();System.Threading.Thread.Sleep(5);}}
        private static Point Anchor(Screen screen){return new Point(screen.WorkingArea.Left+screen.WorkingArea.Width/2,screen.WorkingArea.Top+screen.WorkingArea.Height/2);}
        private static void ShowAt(ChatWindow window,Screen screen){Call(window,"ShowChatAt",WakeTarget.At(Anchor(screen)));Pump();}
        private static bool Centered(ChatWindow window,Screen screen){var bounds=window.Bounds;var area=screen.WorkingArea;Console.WriteLine("Wake evidence: target="+screen.DeviceName+" work="+area+" actual="+bounds+" dpi="+Native.GetDpiForWindow(window.Handle));return area.Contains(bounds)&&Math.Abs(bounds.Left-(area.Left+(area.Width-bounds.Width)/2))<=2&&Math.Abs(bounds.Top-(area.Top+(area.Height-bounds.Height)/2))<=2;}
        private static void MoveWindow(ChatWindow window,Screen target,Size expected,Action<bool,string> check) {
            var area=target.WorkingArea;
            var during=new System.Collections.Generic.List<Size>();
            var after=new System.Collections.Generic.List<Size>();
            bool released=false;
            EventHandler sized=delegate { (released?after:during).Add(window.Size); };
            var start=window.Location;
            var initial=window.Size;
            var end=new Point(area.Left+40,area.Top+40);
            window.SizeChanged+=sized;
            try {
                Native.SendMessage(window.Handle,0x231,IntPtr.Zero,IntPtr.Zero);
                for(int step=1;step<=80;step++) {
                    int x=start.X+(end.X-start.X)*step/80,y=start.Y+(end.Y-start.Y)*step/80;
                    if(!Native.SetWindowPos(window.Handle,IntPtr.Zero,x,y,0,0,0x15))
                        throw new InvalidOperationException("Could not move the isolated window");
                    Application.DoEvents();
                }
                Pump();
                released=true;
                Native.SendMessage(window.Handle,0x232,IntPtr.Zero,IntPtr.Zero);
                Pump(280);
            } finally { window.SizeChanged-=sized; }
            if(Screen.FromHandle(window.Handle).DeviceName!=target.DeviceName)throw new InvalidOperationException("Move did not reach the intended display");
            Console.WriteLine("Display size: target="+target.DeviceName+" dpi="+Native.GetDpiForWindow(window.Handle)+" size="+window.Size+
                " during drag=["+string.Join(", ",during)+"] after release=["+string.Join(", ",after)+"]");
            check(during.Count==0,"the outer frame holds its size through the display seam until release");
            check(window.Size==expected,"the released window uses the destination display's intended size");
            if(initial!=expected) {
                bool animations=true;
                Native.SystemParametersInfo(0x1042,0,ref animations,0);
                if(animations&&SystemInformation.UIEffectsEnabled&&(Math.Abs(initial.Width-expected.Width)>12||
                    Math.Abs(initial.Height-expected.Height)>12))
                    check(after.Count>1,"an enabled release animation uses intermediate sizes");
            }
            var previous=initial;
            bool monotonic=true;
            foreach(var size in after) {
                monotonic&=Between(size.Width,previous.Width,expected.Width)&&Between(size.Height,previous.Height,expected.Height);
                previous=size;
            }
            check(monotonic,"the release transition approaches the destination size without overshooting");
        }
        private static bool Between(int value,int first,int second){return value>=Math.Min(first,second)&&value<=Math.Max(first,second);}
        private static void SizeCompactWindow(ChatWindow window,bool commit,Action<bool,string> check) {
            var initial=window.Bounds;
            var target=initial;
            target.Width+=24;
            var bounds=new Native.RECT {left=target.Left,top=target.Top,right=target.Right,bottom=target.Bottom};
            var message=Marshal.AllocHGlobal(Marshal.SizeOf(typeof(Native.RECT)));
            try {
                Native.SendMessage(window.Handle,0x231,IntPtr.Zero,IntPtr.Zero);
                Marshal.StructureToPtr(bounds,message,false);
                Native.SendMessage(window.Handle,0x214,new IntPtr(2),message);
                if(commit)window.Bounds=target;
                Native.SendMessage(window.Handle,0x232,IntPtr.Zero,IntPtr.Zero);
            } finally { Marshal.FreeHGlobal(message); }
            Pump();
            if(commit)
                check(window.Bounds==target&&WindowSettings.Load().Mode=="custom","committing an actual edge resize switches to custom mode");
            else
                check(window.Bounds==initial&&WindowSettings.Load().Mode=="compact","discarding an edge resize keeps the compact preset");
        }
        internal static void Core(Action<bool,string> check){
            Rectangle left=new Rectangle(-1920,0,1920,1040),right=new Rectangle(0,40,2560,1400);
            check(WakePlacement.Center(new SizeF(410,616),1,left)==new Rectangle(-1165,212,410,616),"wake geometry centers on negative-coordinate work area");
            check(WakePlacement.Center(new SizeF(410,616),2,right)==new Rectangle(870,124,820,1232),"wake geometry preserves logical size at 200 percent");
            check(WakePlacement.Center(new SizeF(752,720),1.5f,left).Size==new Size(1128,1040),"reading size is clamped to available height before centering");
            var custom=new Rectangle(-1700,100,600,800);
            check(WakePlacement.Fit(custom,left)==custom,"same-screen fit preserves manual position and size");
            check(left.Contains(WakePlacement.Fit(new Rectangle(-2600,-300,3000,2400),left)),"disconnected or smaller monitor fit keeps the whole window visible");
            check(WakePlacement.Center(new SizeF(410,616),1.5f,new Rectangle(300,-900,900,600))==new Rectangle(442,-900,615,600),"vertical monitor work area is centered without covering its taskbar");
            check(WindowModes.SizeForDisplay(new Size(900,1200),null,2f,new Size(1100,1000))==new Size(750,1000),
                "an unfamiliar shorter work area scales both dimensions by the same factor");
            check(WindowModes.SizeForDisplay(new Size(900,1200),null,1.75f,new Size(2560,1516))==new Size(900,1200),
                "an unfamiliar high-DPI display keeps the outer pixel size when it fits");
        }
        private static void PerDisplay(Action<bool,string> check,Screen primary,Screen secondary,string root) {
            var files=new[]{"webview-bounds.txt","window-settings.json","monitor-window-sizes.json"}.Select(name=>Path.Combine(root,name)).ToArray();
            var prior=files.Select(file=>File.Exists(file)?File.ReadAllBytes(file):null).ToArray();
            try {
                foreach(var file in files)File.Delete(file);
                var settings=WindowSettings.Defaults();
                settings.Mode="compact";
                settings.ToggleKeys=(int)(Keys.Control|Keys.Alt|Keys.Shift|Keys.F23);
                settings.CaptureKeys=(int)(Keys.Control|Keys.Alt|Keys.Shift|Keys.F24);
                settings.AutomaticSelection=false;
                settings.Save();
                GettingStarted.Acknowledge();
                Size firstSize,secondSize;
                using(var window=new ChatWindow(new[]{"--background"})){
                    Set(window,"initializing",true);
                    ShowAt(window,primary);
                    firstSize=window.Size;
                    check(firstSize==WindowModes.CompactSize(primary.WorkingArea.Size),"first opening on the primary display uses the portrait reference");
                    var scale=Math.Min(1d,Math.Min(secondary.WorkingArea.Width/(double)firstSize.Width,secondary.WorkingArea.Height/(double)firstSize.Height));
                    var expected=new Size((int)Math.Round(firstSize.Width*scale),(int)Math.Round(firstSize.Height*scale));
                    MoveWindow(window,secondary,expected,check);
                    check(WindowSettings.Load().Mode=="compact","crossing to a first-time display retains the compact mode");
                    SizeCompactWindow(window,false,check);
                    SizeCompactWindow(window,true,check);
                    secondSize=window.Size;
                    MoveWindow(window,primary,firstSize,check);
                    MoveWindow(window,secondary,secondSize,check);
                    Set(window,"quitting",true);window.Close();Pump();
                }
                using(var restarted=new ChatWindow(new[]{"--background"})){
                    Set(restarted,"initializing",true);
                    ShowAt(restarted,secondary);
                    check(restarted.Size==secondSize&&(float)Field(restarted,"dpiScale")==WindowDpi.Scale(restarted),
                        "restarting on the second display restores its saved size and matching chrome DPI");
                    ShowAt(restarted,primary);
                    check(restarted.Size==firstSize&&Centered(restarted,primary),"after restart the hotkey wake uses the first display's saved size");
                    Set(restarted,"quitting",true);restarted.Close();Pump();
                }
            }finally{
                for(int i=0;i<files.Length;i++){
                    if(prior[i]==null)File.Delete(files[i]);
                    else File.WriteAllBytes(files[i],prior[i]);
                }
            }
        }
        internal static void Desktop(Action<bool,string> check,string root){
            var screens=Screen.AllScreens.OrderBy(s=>s.Bounds.Left).ToArray();
            if(screens.Length<2){Console.WriteLine("SKIP physical dual-monitor wake checks: fewer than two connected displays");return;}
            Screen left=screens[0],right=screens[screens.Length-1];
            var primary=screens.First(s=>s.Primary);
            PerDisplay(check,primary,screens.First(s=>s.DeviceName!=primary.DeviceName),root);
            var settings=WindowSettings.Defaults();settings.ToggleKeys=(int)(Keys.Control|Keys.Alt|Keys.Shift|Keys.F23);settings.CaptureKeys=(int)(Keys.Control|Keys.Alt|Keys.Shift|Keys.F24);settings.ChatMode="translate";settings.Save();GettingStarted.Acknowledge();
            var previousForeground=Native.GetForegroundWindow();
            try{
             using(var window=new ChatWindow(new[]{"--background"})){
                Set(window,"initializing",true);Set(window,"allowShow",true);window.Text="DeepSeek-Reflex isolated wake acceptance";window.Show();Pump();
                Screen pointer=left;Set(window,"captureWakeTarget",new Func<WakeTarget>(delegate{return WakeTarget.At(Anchor(pointer));}));
                ShowAt(window,left);window.Bounds=WakePlacement.Fit(new Rectangle(left.WorkingArea.Left+40,left.WorkingArea.Top+40,window.Width,window.Height),left.WorkingArea);Pump();
                var original=window.Bounds;var browser=Field(window,"browser");
                // The full suite may have already opened a window on this display.
                var destinationSize=new MonitorWindowSizes().Find(right,settings.Mode);
                var missing=WakeTarget.At(Anchor(left));typeof(WakeTarget).GetField("device",Flags).SetValue(missing,"disconnected-fixture-display");check(missing.Resolve().DeviceName==left.DeviceName,"captured target with a missing display identity resolves to an available screen");
                pointer=right;Pump();check(window.Bounds==original,"moving the pointer target alone never moves the chat window");
                Call(window,"ToggleWindow");Pump();check(window.Visible&&window.WindowState==FormWindowState.Normal&&Centered(window,right),"visible chat on another screen relocates instead of toggling closed");
                var expected=destinationSize.HasValue?WindowModes.FitSize(destinationSize.Value,WindowDpi.Scale(window),right.WorkingArea.Size)
                    :WindowModes.FitSize(original.Size,1f,right.WorkingArea.Size);
                check(Math.Abs(window.Width-expected.Width)<=2&&Math.Abs(window.Height-expected.Height)<=2,"physical cross-DPI wake uses the saved size or keeps the source outer size");
                check(Object.ReferenceEquals(browser,Field(window,"browser"))&&((WindowSettings)Field(window,"settings")).ChatMode=="translate","wake retains the existing WebView and chat mode");
                var smooth=(SmoothFrame)Field(window,"smoothFrame");check(smooth.Aligned&&smooth.Visible,"cross-screen wake retains aligned native rounded corners");
                var manual=WakePlacement.Fit(new Rectangle(right.WorkingArea.Left+26,right.WorkingArea.Top+32,window.Width,window.Height),right.WorkingArea);window.Bounds=manual;Pump();
                window.Hide();ShowAt(window,right);check(window.Bounds==manual,"same-screen tray-hidden wake preserves the last manual rectangle");
                Call(window,"ToggleWindow");Pump();check(window.WindowState==FormWindowState.Minimized,"visible same-screen toggle still minimizes by default");
                Call(window,"ToggleWindow");Pump();check(window.WindowState==FormWindowState.Normal&&window.Bounds==manual,"same-screen minimized wake restores the prior rectangle");
                pointer=left;Call(window,"ToggleWindow");Pump();check(Centered(window,left),"returning to a previously used screen recenters instead of restoring a per-screen history");
                Call(window,"SetPinned",true);pointer=right;Call(window,"ToggleWindow");Pump();check(window.TopMost&&Centered(window,right)&&smooth.Aligned,"pinned chat moves and remains pinned with aligned corners");Call(window,"SetPinned",false);
                Set(window,"settingsOpen",true);var modalBounds=window.Bounds;pointer=left;Call(window,"ToggleWindow");Pump();check(window.Bounds==modalBounds&&window.Visible,"settings modal routing does not relocate the owner");Set(window,"settingsOpen",false);
                Set(window,"guideOpen",true);Call(window,"ShowChat");Pump();check(window.Bounds==modalBounds,"help modal routing does not relocate the owner");Set(window,"guideOpen",false);
                var capture=WakeTarget.At(Anchor(left));pointer=right;
                ((Task)Call(window,"PresentSelectionAt",SelectionResult.Fail("隔离取词演示"),capture)).GetAwaiter().GetResult();Pump();check(Centered(window,left),"selection completion uses its captured target despite a later pointer change");
                window.Hide();pointer=right;var tray=(ContextMenuStrip)Call(window,"BuildMenu");((ToolStripMenuItem)tray.Items[0]).PerformClick();pointer=left;Pump();check(window.Visible&&Centered(window,right),"tray opening snapshots the target before queued UI work");
                window.Hide();pointer=left;Native.PostMessage(window.Handle,Native.OpenMessage,IntPtr.Zero,IntPtr.Zero);Pump();check(window.Visible&&Centered(window,left),"existing-instance open message uses unified wake positioning");
                window.WindowState=FormWindowState.Maximized;Pump();pointer=right;Call(window,"ToggleWindow");Pump();
                check(window.Visible&&window.WindowState==FormWindowState.Maximized&&Screen.FromHandle(window.Handle).DeviceName==right.DeviceName,"maximized chat moves to the target screen and stays maximized");
                window.WindowState=FormWindowState.Normal;Pump();check(Centered(window,right),"restoring a relocated maximized chat returns to its centered normal rectangle");
                var stored=File.ReadAllText(Path.Combine(Preferences.Root,"webview-bounds.txt"));check(stored.StartsWith(window.Left+","+window.Top+","),"wake stores the relocated normal position in the existing preference file");
                pointer=right;var liveSettings=(WindowSettings)Field(window,"settings");liveSettings.HideToTrayOnToggle=true;Call(window,"ToggleWindow");Pump();check(!window.Visible,"same-screen toggle retains the optional hide-to-tray setting");
                pointer=left;Call(window,"ToggleWindow");Pump();check(window.Visible&&Centered(window,left),"tray-hidden cross-screen toggle relocates and opens the chat");liveSettings.HideToTrayOnToggle=false;
                Call(window,"ShowChatAt",WakeTarget.At(Anchor(right)));
                typeof(Form).GetMethod("OnResizeBegin",Flags).Invoke(window,new object[]{EventArgs.Empty});
                var dragged=WakePlacement.Fit(new Rectangle(right.WorkingArea.Left+18,right.WorkingArea.Top+24,window.Width,window.Height),right.WorkingArea);window.Bounds=dragged;
                typeof(Form).GetMethod("OnResizeEnd",Flags).Invoke(window,new object[]{EventArgs.Empty});Pump();check(window.Bounds==dragged,"queued DPI centering never overwrites a subsequent manual drag");
                Call(window,"SwitchMode","compact");ShowAt(window,left);check(((WindowSettings)Field(window,"settings")).Mode=="compact"&&Centered(window,left),"compact mode survives an actual cross-screen wake");
                Call(window,"SwitchMode","reading");ShowAt(window,right);check(((WindowSettings)Field(window,"settings")).Mode=="reading"&&Centered(window,right),"reading mode survives an actual cross-screen wake");
                if(Native.GetForegroundWindow()==window.Handle)check(window.ContainsFocus,"wake activates the isolated chat window and gives it keyboard focus");else Console.WriteLine("SKIP physical foreground focus: Windows denied foreground activation");
                using(var image=new Bitmap(window.Width,window.Height)){window.DrawToBitmap(image,window.ClientRectangle);image.Save(Path.Combine(root,"wake-native-window.png"));}
                Set(window,"quitting",true);window.Close();Pump();
             }
             foreach(bool changeScreen in new[]{true,false}){
                var initial=WakePlacement.Fit(new Rectangle(left.WorkingArea.Left+40,left.WorkingArea.Top+40,820,1232),left.WorkingArea);
                File.Delete(Path.Combine(root,MonitorWindowSizes.FileName));
                Preferences.Write("webview-bounds.txt",string.Join(",",initial.X,initial.Y,initial.Width,initial.Height));
                using(var startup=new ChatWindow(new string[0])){
                    Set(startup,"initializing",true);Set(startup,"startupTarget",WakeTarget.At(Anchor(changeScreen?right:left)));
                    startup.Show();Pump();
                    check(changeScreen?Centered(startup,right):startup.Bounds==initial,changeScreen?"foreground startup centers on the captured different display":"foreground startup on the same display retains its last rectangle");
                    Set(startup,"quitting",true);startup.Close();Pump();
                }
             }
            }finally{if(previousForeground!=IntPtr.Zero)Native.SetForegroundWindow(previousForeground);}
        }
    }
}
