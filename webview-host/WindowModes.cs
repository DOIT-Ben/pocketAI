using System;
using System.Drawing;
namespace DeepSeekFloat
{
    internal static class WindowModes
    {
        internal static Size CompactSize(Size available)
        {
            // 900 × 1200 physical pixels, fitted in whole 3 × 4 units so
            // limiting either dimension keeps the same aspect ratio.
            int units=Math.Min(300,Math.Min(available.Width/3,available.Height/4));
            if(units>0)return new Size(units*3,units*4);
            return new Size(Math.Max(1,Math.Min(3,available.Width)),Math.Max(1,Math.Min(4,available.Height)));
        }
        internal static Rectangle FitCompact(Rectangle current,Rectangle area)
        {
            return WakePlacement.Fit(new Rectangle(current.Location,CompactSize(area.Size)),area);
        }
        internal static Rectangle Calculate(string mode,Rectangle current,Rectangle area,float scale)
        {
            var size=mode=="reading"
                ?new Size(Math.Min((int)Math.Round(752*scale),area.Width),Math.Min((int)Math.Round(720*scale),area.Height))
                :CompactSize(area.Size);
            int x=current.X+(current.Width-size.Width)/2,y=current.Y+(current.Height-size.Height)/2;
            return WakePlacement.Fit(new Rectangle(new Point(x,y),size),area);
        }
    }
}
