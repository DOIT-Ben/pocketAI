using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Automation;
using System.Windows.Forms;

namespace DeepSeekFloat
{
    internal sealed class SelectionResult
    {
        internal string Text, Error, Method;
        internal bool NoSelection;
        internal static SelectionResult Fail(string error) { return new SelectionResult { Error=error }; }
    }
    internal static class SelectionCapture
    {
        internal const int Limit=20000;
        private static int automationBusy, clipboardBusy;
        private static SelectionResult Validate(string text, string method)
        {
            if(string.IsNullOrWhiteSpace(text))
                return new SelectionResult { NoSelection=true, Error="没有取到文字。请先选中文字，再按取词快捷键。" };
            if (text.Length>Limit) return SelectionResult.Fail("这段文字太长，请选择不超过 20,000 字的内容。");
            return new SelectionResult { Text=text, Method=method };
        }
        private static bool SameWindow(IntPtr source) { return source!=IntPtr.Zero && Native.GetForegroundWindow()==source; }
        private static bool ModifierDown() { return (Native.GetAsyncKeyState(0x11)<0 || Native.GetAsyncKeyState(0x10)<0 || Native.GetAsyncKeyState(0x12)<0); }
        private static SelectionResult ReadAutomation()
        {
            // A thrown walk is inconclusive. Do not fall through to Ctrl+C.
            try {
                return ReadElement(AutomationElement.FocusedElement);
            } catch(Exception) { return SelectionResult.Fail("无法确认输入框是否可安全取词。请手动复制后，从设置导入。"); }
        }
        internal static SelectionResult ReadElement(AutomationElement element)
        {
            if(element==null) return null;
            for(int i=0;i<5 && element!=null;i++) {
                if(element.Current.IsPassword) return SelectionResult.Fail("密码输入框不支持取词。");
                object pattern;
                if(element.TryGetCurrentPattern(TextPattern.Pattern,out pattern)) {
                    var ranges=((TextPattern)pattern).GetSelection();
                    string text="";
                    foreach(var range in ranges) { text+=range.GetText(Limit+1); if(text.Length>Limit) break; }
                    return Validate(text,"UI Automation");
                }
                element=TreeWalker.ControlViewWalker.GetParent(element);
            }
            return null;
        }
        internal static async Task<SelectionResult> CaptureAsync(IntPtr source)
        {
            uint pid; Native.GetWindowThreadProcessId(source,out pid);
            if(pid==(uint)Process.GetCurrentProcess().Id || !SameWindow(source)) return SelectionResult.Fail("请在其他窗口选中文字后，按取词快捷键。");
            for(int i=0;i<40 && ModifierDown();i++) await Task.Delay(20);
            if(ModifierDown() || !SameWindow(source)) return SelectionResult.Fail("取词已取消，请松开快捷键后重试。");
            if(Interlocked.CompareExchange(ref automationBusy,1,0)!=0) return SelectionResult.Fail("上一次取词还在等待应用响应，请稍后重试。");
            var task=Task.Run(delegate { try { return ReadAutomation(); } finally { Interlocked.Exchange(ref automationBusy,0); } });
            if(await Task.WhenAny(task,Task.Delay(900))!=task) return SelectionResult.Fail("此应用取词响应较慢。可先复制文字，再从设置导入。");
            var result=await task;
            if(!SameWindow(source)) return SelectionResult.Fail("当前窗口已切换，取词已取消。");
            if(result!=null) return result;
            return await CopySelectionAsync(source);
        }
        // Passive detection never simulates Ctrl+C and never reads the clipboard.
        internal static async Task<SelectionResult> ReadOnlyAsync(IntPtr source,System.Drawing.Point point)
        {
            uint pid; Native.GetWindowThreadProcessId(source,out pid);
            if(pid==(uint)Process.GetCurrentProcess().Id || !SameWindow(source)) return null;
            if(Interlocked.CompareExchange(ref automationBusy,1,0)!=0) return null;
            var task=Task.Run(delegate {
                try {
                    var focused=AutomationElement.FocusedElement;
                    if(focused!=null&&focused.Current.IsPassword)return null;
                    bool knownFocus=focused!=null&&focused.Current.ProcessId==(int)pid;
                    var fromFocus=knownFocus?ReadElement(focused):null;
                    if(fromFocus!=null&&!fromFocus.NoSelection)return fromFocus;

                    var atPoint=AutomationElement.FromPoint(new System.Windows.Point(point.X,point.Y));
                    if(atPoint==null||atPoint.Current.ProcessId!=(int)pid)return null;
                    var fromPoint=ReadElement(atPoint);
                    if(fromPoint!=null&&!fromPoint.NoSelection)return fromPoint;
                    // An empty selection can permit copying. An unverified focus cannot.
                    if(!knownFocus||!Object.Equals(focused.GetCurrentPropertyValue(AutomationElement.IsPasswordProperty,true),false))
                        return null;
                    return new SelectionResult { NoSelection=true };
                }catch(Exception) { return null; }
                finally { Interlocked.Exchange(ref automationBusy,0); }
            });
            if(await Task.WhenAny(task,Task.Delay(900))!=task || !SameWindow(source)) return null;
            return await task;
        }
        internal static async Task<SelectionResult> CompleteAutomaticAsync(IntPtr source,SelectionResult probe,bool compatibility,Func<bool> current)
        {
            if(!current()||!SameWindow(source)||probe==null)return null;
            if(!compatibility||!probe.NoSelection)return probe;
            return await CopySelectionAsync(source,current);
        }
        internal static SelectionResult FromClipboard()
        {
            try {
                if(!Clipboard.ContainsText()) return SelectionResult.Fail("剪贴板里没有文字，请先复制，再导入或取词。");
                return Validate(Clipboard.GetText(),"剪贴板导入");
            }
            catch(ExternalException) { return SelectionResult.Fail("剪贴板正忙，请稍后重试。"); }
        }
        // Keep a materialized snapshot, not a delayed IDataObject owned by another application.
        private static DataObject Snapshot()
        {
            var source=Clipboard.GetDataObject();
            if(source==null) return null;
            var target=new DataObject();
            var formats=source.GetFormats(false);
            if(formats.Length>32) throw new InvalidOperationException();
            foreach(string format in formats) {
                object value=source.GetData(format,false);
                // A format we cannot materialize must not be dropped and then overwritten by Ctrl+C.
                if(value==null) throw new InvalidOperationException();
                var stream=value as MemoryStream;
                if(stream!=null) { if(stream.Length>16*1024*1024) throw new InvalidOperationException(); value=new MemoryStream(stream.ToArray()); }
                else if(value is byte[]) { var bytes=(byte[])value; if(bytes.Length>16*1024*1024) throw new InvalidOperationException(); value=bytes.Clone(); }
                else if(value is Image) value=((Image)value).Clone();
                else if(value is string[]) value=((string[])value).Clone();
                else if(!(value is string) && !(value is int) && !(value is bool)) throw new InvalidOperationException();
                target.SetData(format,false,value);
            }
            return target;
        }
        internal static async Task<SelectionResult> CopySelectionAsync(IntPtr source,Func<bool> current=null)
        {
            if(Interlocked.CompareExchange(ref clipboardBusy,1,0)!=0)
                return SelectionResult.Fail("上一次剪贴板取词尚未结束，请稍后重试。");

            uint before=0,copied=0;
            DataObject previous=null;
            try {
                if(!CanCopy(source,current))return SelectionResult.Fail("取词环境已变化，请重试。");
                before=Native.GetClipboardSequenceNumber();
                try { previous=Snapshot(); }
                catch(Exception) { return SelectionResult.Fail("当前剪贴板无法安全保留。请手动复制后，从设置导入。"); }
                if(!CanCopy(source,current)||Native.GetClipboardSequenceNumber()!=before)
                    return SelectionResult.Fail("取词环境已变化，请重试。");

                var input=new[]{Native.Key(0x11,false),Native.Key(0x43,false),Native.Key(0x43,true),Native.Key(0x11,true)};
                if(Native.SendInput(4,input,Marshal.SizeOf(typeof(Native.INPUT)))!=4)
                    return SelectionResult.Fail("此窗口不支持快捷取词，请手动复制后导入。");
                for(int i=0;i<25;i++) {
                    await Task.Delay(20);
                    uint sequence=Native.GetClipboardSequenceNumber();
                    if(sequence==before)continue;
                    if(!CopyOwnedBy(source))return SelectionResult.Fail("剪贴板已被其他应用更新，取词已取消。");
                    copied=sequence;
                    break;
                }
                if(copied==0)return SelectionResult.Fail("没有检测到复制结果。请先选中文字，或手动复制后导入。");
                if(!SameWindow(source)||(current!=null&&!current()))
                    return SelectionResult.Fail("当前窗口已切换，取词已取消。");
                if(Native.GetClipboardSequenceNumber()!=copied||!CopyOwnedBy(source))
                    return SelectionResult.Fail("剪贴板已被其他应用更新，取词已取消。");
                var result=FromClipboard();
                if(Native.GetClipboardSequenceNumber()!=copied||!CopyOwnedBy(source))
                    return SelectionResult.Fail("剪贴板已被其他应用更新，取词已取消。");
                return result;
            } finally {
                if(copied!=0&&Native.GetClipboardSequenceNumber()==copied&&CopyOwnedBy(source))
                    RestoreClipboard(previous);
                Interlocked.Exchange(ref clipboardBusy,0);
            }
        }
        internal static async Task<string> WithTemporaryClipboardAsync(DataObject data,Func<bool> current,Func<Func<bool>,Task<string>> paste)
        {
            if(!current()||ModifierDown()||Interlocked.CompareExchange(ref clipboardBusy,1,0)!=0)return "busy";
            uint ownedSequence=0;
            DataObject previous=null;
            uint process=(uint)Process.GetCurrentProcess().Id;
            try {
                uint before=Native.GetClipboardSequenceNumber();
                try{previous=Snapshot();}catch(Exception){return "clipboard-unavailable";}
                if(!current()||ModifierDown()||Native.GetClipboardSequenceNumber()!=before)return "busy";
                try{Clipboard.SetDataObject(data,true);}catch(ExternalException){return "clipboard-unavailable";}
                uint sequence=Native.GetClipboardSequenceNumber();
                if(!ClipboardOwnedBy(process)||sequence==before)return "busy";
                ownedSequence=sequence;
                if(!current()||ModifierDown())return "busy";
                return await paste(delegate {
                    return current()&&!ModifierDown()&&Native.GetClipboardSequenceNumber()==ownedSequence&&ClipboardOwnedBy(process);
                });
            } finally {
                if(ownedSequence!=0&&Native.GetClipboardSequenceNumber()==ownedSequence&&ClipboardOwnedBy(process))
                    RestoreClipboard(previous);
                Interlocked.Exchange(ref clipboardBusy,0);
            }
        }

        private static void RestoreClipboard(DataObject previous)
        {
            try{if(previous==null)Clipboard.Clear();else Clipboard.SetDataObject(previous,true);}
            catch(ExternalException){}
        }

        private static bool CanCopy(IntPtr source,Func<bool> current)
        {
            return SameWindow(source)&&!ModifierDown()&&(current==null||current());
        }
        private static bool CopyOwnedBy(IntPtr source)
        {
            uint expected;
            if(source==IntPtr.Zero)return false;
            Native.GetWindowThreadProcessId(source,out expected);
            return ClipboardOwnedBy(expected);
        }
        private static bool ClipboardOwnedBy(uint expected)
        {
            uint actual;
            var owner=Native.GetClipboardOwner();
            if(owner==IntPtr.Zero||expected==0)return false;
            Native.GetWindowThreadProcessId(owner,out actual);
            return expected==actual;
        }
    }
}
