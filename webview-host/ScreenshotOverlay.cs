using System;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Windows.Forms;

namespace DeepSeekFloat
{
    internal sealed class ScreenshotOverlay : Form
    {
        private const int MaxPixels=32*1024*1024, MaxPngBytes=8*1024*1024;
        private readonly Bitmap screen;
        private Point? anchor;
        private Rectangle selected;

        internal ScreenshotOverlay(Rectangle area)
        {
            if(area.Width<1||area.Height<1||(long)area.Width*area.Height>MaxPixels)
                throw new ArgumentException("截图区域超出大小限制。");
            screen=new Bitmap(area.Width,area.Height,PixelFormat.Format32bppRgb);
            try {
                using(var graphics=Graphics.FromImage(screen))
                    graphics.CopyFromScreen(area.Location,Point.Empty,area.Size,CopyPixelOperation.SourceCopy);
            } catch {screen.Dispose();throw;}
            FormBorderStyle=FormBorderStyle.None;ShowInTaskbar=false;TopMost=true;
            StartPosition=FormStartPosition.Manual;AutoScaleMode=AutoScaleMode.None;
            Bounds=area;DoubleBuffered=true;KeyPreview=true;Cursor=Cursors.Cross;
            Text="拖动框选截图，Esc 取消";
        }

        internal byte[] Pick()
        {
            if(ShowDialog()!=DialogResult.OK)return null;
            using(var region=screen.Clone(selected,PixelFormat.Format32bppRgb))
            using(var stream=new MemoryStream()){
                region.Save(stream,ImageFormat.Png);
                if(stream.Length>MaxPngBytes)throw new ArgumentException("截图太大，请框选更小的区域。");
                return stream.ToArray();
            }
        }

        internal static Rectangle SelectionBounds(Point start,Point end,Size bounds)
        {
            return Rectangle.Intersect(new Rectangle(Point.Empty,bounds),Rectangle.FromLTRB(
                Math.Min(start.X,end.X),Math.Min(start.Y,end.Y),Math.Max(start.X,end.X),Math.Max(start.Y,end.Y)));
        }

        protected override bool ProcessCmdKey(ref Message message,Keys keyData)
        {
            if(keyData==Keys.Escape){DialogResult=DialogResult.Cancel;return true;}
            return base.ProcessCmdKey(ref message,keyData);
        }

        protected override void OnMouseDown(MouseEventArgs e)
        {
            base.OnMouseDown(e);
            if(e.Button!=MouseButtons.Left)return;
            anchor=e.Location;Capture=true;selected=Rectangle.Empty;Invalidate();
        }

        protected override void OnMouseMove(MouseEventArgs e)
        {
            base.OnMouseMove(e);
            if(!anchor.HasValue)return;
            selected=SelectionBounds(anchor.Value,e.Location,screen.Size);Invalidate();
        }

        protected override void OnMouseUp(MouseEventArgs e)
        {
            base.OnMouseUp(e);
            if(e.Button!=MouseButtons.Left||!anchor.HasValue)return;
            selected=SelectionBounds(anchor.Value,e.Location,screen.Size);
            anchor=null;Capture=false;
            if(selected.Width>=3&&selected.Height>=3)DialogResult=DialogResult.OK;
            else Invalidate();
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            e.Graphics.DrawImageUnscaled(screen,Point.Empty);
            using(var veil=new SolidBrush(Color.FromArgb(120,0,0,0)))e.Graphics.FillRectangle(veil,ClientRectangle);
            if(selected.Width>0&&selected.Height>0){
                e.Graphics.DrawImage(screen,selected,selected,GraphicsUnit.Pixel);
                e.Graphics.DrawRectangle(Pens.White,selected.X,selected.Y,selected.Width-1,selected.Height-1);
            }
        }

        protected override void Dispose(bool disposing)
        {
            if(disposing&&screen!=null)screen.Dispose();
            base.Dispose(disposing);
        }
    }
}
