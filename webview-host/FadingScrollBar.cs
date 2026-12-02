using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Windows.Forms;

namespace DeepSeekFloat
{
    internal struct ScrollRange
    {
        internal readonly int Offset, Extent, Page;
        internal ScrollRange(int offset, int extent, int page)
        {
            Offset = offset;
            Extent = extent;
            Page = page;
        }

        internal int Maximum { get { return Math.Max(0, Extent - Page); } }
    }

    internal sealed class FadingScrollBar : Control
    {
        private readonly Action<int> seek;
        private readonly UiMotion opacity;
        private readonly Timer idle = new Timer { Interval = 850 };
        private ScrollRange range;
        private float scale = 1f;
        private bool hovered, dragging;
        private int grabOffset;

        internal FadingScrollBar(Action<int> seek)
        {
            this.seek = seek;
            Name = "vertical-scroll";
            AccessibleName = "垂直滚动条";
            AccessibleRole = AccessibleRole.ScrollBar;
            TabStop = false;
            SetStyle(ControlStyles.Selectable, false);
            SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint |
                ControlStyles.OptimizedDoubleBuffer | ControlStyles.ResizeRedraw, true);
            opacity = new UiMotion(this);
            idle.Tick += delegate { idle.Stop(); opacity.To(0, 160); };
            Visible = false;
        }

        internal static int HitWidth(float scale) { return Math.Max(1, (int)Math.Round(16 * scale)); }
        internal static int NativeOverhang(float scale)
        {
            return Math.Max(SystemInformation.VerticalScrollBarWidth * 2, (int)Math.Ceiling(32 * scale));
        }

        internal void Arrange(Rectangle bounds, float scale)
        {
            this.scale = scale;
            Bounds = bounds;
        }

        internal void UpdateRange(ScrollRange next, bool userScrolled = false)
        {
            bool changed = next.Offset != range.Offset || next.Extent != range.Extent || next.Page != range.Page;
            bool moved = next.Offset != range.Offset;
            range = next;
            Visible = next.Page > 0 && next.Maximum > 0;
            if (moved && userScrolled) Reveal();
            if (changed) Invalidate();
        }

        internal void Reveal()
        {
            if (!Visible) return;
            opacity.To(1, PanelTheme.HoverDuration);
            HoldOrFade();
        }

        private void HoldOrFade()
        {
            idle.Stop();
            if (Visible && !hovered && !dragging) idle.Start();
        }

        private int S(int value) { return Math.Max(1, (int)Math.Round(value * scale)); }

        private Rectangle Track
        {
            get {
                int inset = Math.Min(S(4), Math.Max(0, (Height - 1) / 2));
                return new Rectangle(0, inset, Width, Math.Max(1, Height - 2 * inset));
            }
        }

        private Rectangle Thumb
        {
            get {
                var track = Track;
                int height = Math.Min(track.Height, Math.Max(Math.Min(S(24), track.Height - 1),
                    (int)Math.Round(track.Height * (range.Page / (double)Math.Max(1, range.Extent)))));
                int top = track.Top + (int)Math.Round((track.Height - height) *
                    (range.Offset / (double)Math.Max(1, range.Maximum)));
                return new Rectangle(0, top, Width, Math.Max(1, height));
            }
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            base.OnPaint(e);
            if (range.Maximum == 0 || opacity.Value <= 0) return;
            var thumb = Thumb;
            int width = Math.Min(Width, S(hovered || dragging ? 6 : 4));
            Color ink = SystemInformation.HighContrast ? SystemColors.WindowText : PanelTheme.Ink;
            float weight = dragging || SystemInformation.HighContrast ? 0.9f : hovered ? 0.67f : 0.46f;
            e.Graphics.SmoothingMode = SmoothingMode.AntiAlias;
            var bounds = new RectangleF((Width - width) / 2f, thumb.Top, width, thumb.Height);
            using (var path = PanelTheme.Rounded(bounds, Math.Min(width, thumb.Height) / 2f))
            using (var brush = new SolidBrush(PanelTheme.Mix(BackColor, ink, weight * opacity.Value)))
                e.Graphics.FillPath(brush, path);
        }

        protected override void OnMouseEnter(EventArgs e)
        {
            base.OnMouseEnter(e);
            hovered = true;
            Reveal();
            Invalidate();
        }

        protected override void OnMouseLeave(EventArgs e)
        {
            base.OnMouseLeave(e);
            hovered = false;
            HoldOrFade();
            Invalidate();
        }

        protected override void OnMouseWheel(MouseEventArgs e)
        {
            base.OnMouseWheel(e);
            var wheel = e as HandledMouseEventArgs;
            if (wheel != null) wheel.Handled = true;
        }

        protected override void OnMouseDown(MouseEventArgs e)
        {
            base.OnMouseDown(e);
            if (e.Button != MouseButtons.Left || range.Maximum == 0) return;
            var thumb = Thumb;
            grabOffset = thumb.Contains(e.Location) ? e.Y - thumb.Top : thumb.Height / 2;
            dragging = true;
            Capture = true;
            Reveal();
            Seek(e.Y);
            Invalidate();
        }

        protected override void OnMouseMove(MouseEventArgs e)
        {
            base.OnMouseMove(e);
            if (dragging) Seek(e.Y);
        }

        protected override void OnMouseUp(MouseEventArgs e)
        {
            base.OnMouseUp(e);
            if (e.Button == MouseButtons.Left && dragging) Capture = false;
        }

        protected override void OnMouseCaptureChanged(EventArgs e)
        {
            base.OnMouseCaptureChanged(e);
            if (Capture || !dragging) return;
            dragging = false;
            HoldOrFade();
            Invalidate();
        }

        private void Seek(int y)
        {
            var track = Track;
            int travel = track.Height - Thumb.Height;
            if (travel <= 0) return;
            double fraction = (y - track.Top - grabOffset) / (double)travel;
            seek((int)Math.Round(range.Maximum * Math.Max(0, Math.Min(1, fraction))));
        }

        protected override void OnVisibleChanged(EventArgs e)
        {
            base.OnVisibleChanged(e);
            if (Visible || opacity == null) return;
            hovered = dragging = false;
            if (Capture) Capture = false;
            idle.Stop();
            opacity.To(0, 0);
        }

        protected override void Dispose(bool disposing)
        {
            if (disposing) {
                idle.Dispose();
                opacity.Dispose();
            }
            base.Dispose(disposing);
        }
    }
}
