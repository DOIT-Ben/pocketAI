using System;
using System.Windows.Forms;
namespace DeepSeekFloat
{
    internal enum HotkeyAvailability { All, ToggleOnly, None }
    internal sealed class HotkeyBindings : IDisposable
    {
        private readonly IntPtr window;
        internal HotkeyAvailability Availability {get;private set;}
        internal int ToggleKeys { get; private set; }
        internal int CaptureKeys { get; private set; }
        internal int ScreenshotKeys { get; private set; }
        internal bool ToggleRegistered { get; private set; }
        internal bool CaptureRegistered { get; private set; }
        internal bool ScreenshotRegistered { get; private set; }
        internal HotkeyBindings(IntPtr window,int toggle,int capture,int screenshot=0)
        {
            this.window=window;ToggleKeys=toggle;CaptureKeys=capture;ScreenshotKeys=screenshot;
        }
        internal static string Validate(int toggle,int capture,int screenshot=0)
        {
            if(!ValidKey(toggle)||!ValidKey(capture))return "快捷键需要 Ctrl 或 Alt，再配合字母、数字或功能键。";
            if(toggle==capture)return "唤出键和取词键不能相同。";
            if(screenshot!=0) {
                if(!ValidKey(screenshot))return "截图键需要 Ctrl 或 Alt 搭配字母、数字或功能键。";
                if(screenshot==toggle||screenshot==capture)return "截图键不能与唤出键或取词键相同。";
                var keys=(Keys)screenshot;
                var code=keys&Keys.KeyCode;
                if((keys&Keys.Modifiers)==Keys.Control&&(code==Keys.N||code>=Keys.D1&&code<=Keys.D4))
                    return "该组合键用于小窗内的新建对话或客户端切换。";
            }
            return null;
        }
        internal static bool ValidKey(int value)
        {
            var keys=(Keys)value;int key=(int)(keys&Keys.KeyCode);
            if((value&~((int)Keys.Control|(int)Keys.Alt|(int)Keys.Shift|0xffff))!=0 || (keys&(Keys.Control|Keys.Alt))==0)return false;
            bool allowed=(key>=(int)Keys.A&&key<=(int)Keys.Z)||(key>=(int)Keys.D0&&key<=(int)Keys.D9)||(key>=(int)Keys.F1&&key<=(int)Keys.F24)||key==(int)Keys.Space;
            return allowed && keys!=(Keys.Alt|Keys.F4);
        }
        internal static string Format(int value)
        {
            if(value==0)return "未绑定";
            var keys=(Keys)value;string result="";
            if((keys&Keys.Control)!=0)result+="Ctrl+";
            if((keys&Keys.Alt)!=0)result+="Alt+";
            if((keys&Keys.Shift)!=0)result+="Shift+";
            var key=keys&Keys.KeyCode;string name=key.ToString();
            if(key>=Keys.D0&&key<=Keys.D9)name=((int)key-(int)Keys.D0).ToString();
            return result+name;
        }
        private bool Register(int id,int value)
        {
            var keys=(Keys)value;uint modifiers=0x4000;
            if((keys&Keys.Control)!=0)modifiers|=2;
            if((keys&Keys.Alt)!=0)modifiers|=1;
            if((keys&Keys.Shift)!=0)modifiers|=4;
            return Native.RegisterHotKey(window,id,modifiers,(uint)(keys&Keys.KeyCode));
        }
        private void Release()
        {
            Native.UnregisterHotKey(window,Native.HotkeyId);
            ReleaseCaptureKeys();
            ToggleRegistered=false;
        }
        private void ReleaseCaptureKeys()
        {
            Native.UnregisterHotKey(window,Native.CaptureHotkeyId);
            Native.UnregisterHotKey(window,Native.ScreenshotHotkeyId);
            CaptureRegistered=ScreenshotRegistered=false;
        }
        private bool Restore(bool toggle,bool capture,bool screenshot)
        {
            Release();
            ToggleRegistered=toggle&&Register(Native.HotkeyId,ToggleKeys);
            CaptureRegistered=capture&&Register(Native.CaptureHotkeyId,CaptureKeys);
            ScreenshotRegistered=screenshot&&Register(Native.ScreenshotHotkeyId,ScreenshotKeys);
            return ToggleRegistered==toggle&&CaptureRegistered==capture&&ScreenshotRegistered==screenshot;
        }
        internal string Apply(int toggle,int capture,int screenshot=0)
        {
            string error=Validate(toggle,capture,screenshot);if(error!=null)return error;
            bool toggleActive=ToggleRegistered,captureActive=CaptureRegistered,screenshotActive=ScreenshotRegistered;
            Release();
            ToggleRegistered=Register(Native.HotkeyId,toggle);
            CaptureRegistered=ToggleRegistered&&Register(Native.CaptureHotkeyId,capture);
            ScreenshotRegistered=CaptureRegistered&&screenshot!=0&&Register(Native.ScreenshotHotkeyId,screenshot);
            if(!CaptureRegistered||(screenshot!=0&&!ScreenshotRegistered)) {
                int failedKey=!ToggleRegistered?toggle:!CaptureRegistered?capture:screenshot;
                string restored=Restore(toggleActive,captureActive,screenshotActive)?"原来的设置已保留。":"原快捷键恢复失败，请重新设置。";
                return Format(failedKey)+" 已被占用，请换一组。"+restored;
            }
            ToggleKeys=toggle;CaptureKeys=capture;ScreenshotKeys=screenshot;
            if(Availability==HotkeyAvailability.None)Release();
            else if(Availability==HotkeyAvailability.ToggleOnly)ReleaseCaptureKeys();
            return null;
        }
        internal string SetAvailability(HotkeyAvailability value) {
            bool wantToggle=value!=HotkeyAvailability.None,wantCapture=value==HotkeyAvailability.All;
            bool wantScreenshot=wantCapture&&ScreenshotKeys!=0;
            bool oldToggle=ToggleRegistered,oldCapture=CaptureRegistered,oldScreenshot=ScreenshotRegistered;
            if(!wantCapture&&(CaptureRegistered||ScreenshotRegistered))ReleaseCaptureKeys();
            if(!wantToggle&&ToggleRegistered){Native.UnregisterHotKey(window,Native.HotkeyId);ToggleRegistered=false;}
            if(wantToggle&&!ToggleRegistered)ToggleRegistered=Register(Native.HotkeyId,ToggleKeys);
            if(wantCapture&&ToggleRegistered&&!CaptureRegistered)CaptureRegistered=Register(Native.CaptureHotkeyId,CaptureKeys);
            if(wantScreenshot&&CaptureRegistered&&!ScreenshotRegistered)
                ScreenshotRegistered=Register(Native.ScreenshotHotkeyId,ScreenshotKeys);
            if((wantToggle&&!ToggleRegistered)||(wantCapture&&!CaptureRegistered)||(wantScreenshot&&!ScreenshotRegistered)) {
                Restore(oldToggle,oldCapture,oldScreenshot);
                return "快捷键恢复失败，请检查是否被其他应用占用。";
            }
            Availability=value;return null;
        }
        internal void Suspend() { SetAvailability(HotkeyAvailability.None); }
        internal string Resume() { return SetAvailability(HotkeyAvailability.All); }
        public void Dispose() { Release(); }
    }
}
