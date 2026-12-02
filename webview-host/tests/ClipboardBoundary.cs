using System;
using System.IO;
using System.Windows.Forms;
namespace DeepSeekFloat {
 // Compile the unchanged production capture source with in-memory adapters.
 internal static class Clipboard {
  internal static string Text;
  internal static IDataObject GetDataObject(){if(Native.Scenario==3)return new NullFormatClipboard();var value=new DataObject();value.SetData(DataFormats.UnicodeText,false,Text);return value;}
  internal static bool ContainsText(){return Text!=null;}
  internal static string GetText(){
   if(Native.Scenario==4){Text="OTHER APP TEXT";Native.Sequence++;Native.Owner=new IntPtr(3);}
   return Text;
  }
  internal static void SetDataObject(DataObject value,bool persist){Text=(string)value.GetData(DataFormats.UnicodeText,false);Native.Sequence++;Native.Owner=new IntPtr(4);}
  internal static void Clear(){Text=null;Native.Sequence++;}
 }
 internal static class Native {
  internal struct INPUT{internal int Marker;}
  internal static uint Sequence;
  internal static int Scenario,Sends;
  internal static IntPtr Foreground,Owner;
  internal static uint GetClipboardSequenceNumber(){return Sequence;}
  internal static IntPtr GetClipboardOwner(){return Owner;}
  internal static IntPtr GetForegroundWindow(){return Foreground;}
  internal static short GetAsyncKeyState(int key){return 0;}
  internal static uint GetWindowThreadProcessId(IntPtr window,out uint pid){pid=window==new IntPtr(4)?(uint)System.Diagnostics.Process.GetCurrentProcess().Id:window==new IntPtr(3)?333333u:424242u;return 1;}
  internal static INPUT Key(int key,bool up){return new INPUT{Marker=key};}
  internal static uint SendInput(uint count,INPUT[] inputs,int size){
   Sends++;Clipboard.Text=Scenario==2?"OTHER APP TEXT":"SELECTED TEXT";Sequence++;Owner=new IntPtr(Scenario==2?3:1);
   if(Scenario==1||Scenario==2)Foreground=new IntPtr(2);
   return count;
  }
 }
 internal static class ClipboardBoundary {
  static void Run(int scenario) {
   Clipboard.Text="ORIGINAL";Native.Sequence=100;Native.Foreground=new IntPtr(1);Native.Owner=new IntPtr(3);Native.Scenario=scenario;
   var result=SelectionCapture.CopySelectionAsync(new IntPtr(1)).GetAwaiter().GetResult();
   bool overwritten=scenario==2||scenario==4;
   string expected=overwritten?"OTHER APP TEXT":"ORIGINAL";
   if(Clipboard.Text!=expected)throw new Exception("Clipboard preservation failed: "+scenario);
   if(scenario==0&&result.Text!="SELECTED TEXT")throw new Exception("Successful copy text missing");
   if(scenario!=0&&result.Text!=null)throw new Exception("Cancelled capture returned text");
   Console.WriteLine("PASS in-memory clipboard case "+scenario+": "+(overwritten?"third-party update preserved":"original restored"));
  }
  static void RunNull() {
   Clipboard.Text="ORIGINAL";Native.Sequence=100;Native.Foreground=new IntPtr(1);Native.Owner=new IntPtr(3);Native.Scenario=3;Native.Sends=0;
   var result=SelectionCapture.CopySelectionAsync(new IntPtr(1)).GetAwaiter().GetResult();
   if(Clipboard.Text!="ORIGINAL"||result.Text!=null||Native.Sends!=0)throw new Exception("Null clipboard format was not fail-closed");
   Console.WriteLine("PASS in-memory clipboard case 3: null format skips copy");
  }
  static void Automatic(bool enabled,SelectionResult probe,bool current,int expectedCopies,string expectedText) {
   Clipboard.Text="ORIGINAL";Native.Sequence=100;Native.Foreground=new IntPtr(1);Native.Owner=new IntPtr(3);Native.Scenario=0;Native.Sends=0;
   var result=SelectionCapture.CompleteAutomaticAsync(new IntPtr(1),probe,enabled,()=>current).GetAwaiter().GetResult();
   if(Native.Sends!=expectedCopies||Clipboard.Text!="ORIGINAL"||(result==null?null:result.Text)!=expectedText)
    throw new Exception("Incorrect automatic clipboard policy");
  }
  static void AutomaticCases(){
   var empty=new SelectionResult{NoSelection=true};
   Automatic(false,empty,true,0,null);
   Automatic(true,empty,true,1,"SELECTED TEXT");
   Automatic(true,new SelectionResult{Text="UIA TEXT"},true,0,"UIA TEXT");
   Automatic(true,SelectionResult.Fail("password"),true,0,null);
   Automatic(true,SelectionResult.Fail("limit"),true,0,null);
   Automatic(true,null,true,0,null);
   Automatic(true,empty,false,0,null);
   Console.WriteLine("PASS automatic clipboard policy: opt-in, single copy, valid UIA text, and four rejected paths");
  }
  static void TemporaryClipboardCases() {
   var data=new DataObject();data.SetData(DataFormats.UnicodeText,false,"TEMPORARY FIXTURE");
   Clipboard.Text="ORIGINAL";Native.Sequence=100;Native.Owner=new IntPtr(3);Native.Scenario=0;
   var result=SelectionCapture.WithTemporaryClipboardAsync(data,()=>true,current=>{
    if(!current()||Clipboard.Text!="TEMPORARY FIXTURE")throw new Exception("Temporary content was not scoped to the action");
    return System.Threading.Tasks.Task.FromResult("offered");
   }).GetAwaiter().GetResult();
   if(result!="offered"||Clipboard.Text!="ORIGINAL")throw new Exception("Temporary clipboard did not restore original");
   var stopped=SelectionCapture.WithTemporaryClipboardAsync(data,()=>true,current=>{
    Clipboard.Text="OTHER APP TEXT";Native.Owner=new IntPtr(3);Native.Sequence++;
    if(current())throw new Exception("Paste must stop after a newer clipboard write");
    return System.Threading.Tasks.Task.FromResult("busy");
   }).GetAwaiter().GetResult();
   if(stopped!="busy"||Clipboard.Text!="OTHER APP TEXT")throw new Exception("Temporary restore overwrote a newer copy");
   Console.WriteLine("PASS temporary paste restores original, and stops without overwriting a newer copy");
  }
  [STAThread] static int Main(){try{Run(0);Run(1);Run(2);RunNull();Run(4);AutomaticCases();TemporaryClipboardCases();return 0;}catch(Exception e){Console.WriteLine(e);return 1;}}
 }
 sealed class NullFormatClipboard:IDataObject {
  public object GetData(string format,bool autoConvert){return null;}
  public object GetData(string format){return null;}
  public object GetData(Type format){return null;}
  public bool GetDataPresent(string format,bool autoConvert){return true;}
  public bool GetDataPresent(string format){return true;}
  public bool GetDataPresent(Type format){return false;}
  public string[] GetFormats(){return new[]{"NullFormat"};}
  public string[] GetFormats(bool autoConvert){return new[]{"NullFormat"};}
  public void SetData(object data){}
  public void SetData(string format,object data){}
  public void SetData(Type format,object data){}
  public void SetData(string format,bool autoConvert,object data){}
 }
}
