using System;
using System.Drawing;
using System.Windows.Forms;

namespace DeepSeekFloat
{
    internal sealed class ScrollViewport : Panel
    {
        private sealed class ScrollBody : Panel
        {
            internal event Action WheelScrolled;

            internal void RouteWheel(MouseEventArgs e) { OnMouseWheel(e); }

            protected override void OnMouseWheel(MouseEventArgs e)
            {
                int before = AutoScrollPosition.Y;
                base.OnMouseWheel(e);
                if (before != AutoScrollPosition.Y && WheelScrolled != null) WheelScrolled();
            }
        }

        private readonly ScrollBody content = new ScrollBody { AutoScroll = true, TabStop = false };
        private readonly FadingScrollBar bar;
        private int extent;
        private float scale = 1f;
        private bool arranging;

        internal ScrollViewport()
        {
            BackColor = PanelTheme.Back;
            SetStyle(ControlStyles.Selectable, true);
            TabStop = false;
            bar = new FadingScrollBar(value => ScrollOffset = value) { BackColor = BackColor };
            Controls.Add(content);
            Controls.Add(bar);
            bar.BringToFront();
            bar.MouseWheel += delegate(object sender, MouseEventArgs e) { content.RouteWheel(e); };
            content.Scroll += delegate { UpdateRange(true); };
            content.WheelScrolled += delegate { UpdateRange(true); };
            content.ControlAdded += delegate(object sender, ControlEventArgs e) { e.Control.LocationChanged += ContentMoved; };
            content.ControlRemoved += delegate(object sender, ControlEventArgs e) { e.Control.LocationChanged -= ContentMoved; };
        }

        internal Panel Content { get { return content; } }
        internal int ScrollbarGutter { get { return FadingScrollBar.HitWidth(scale); } }
        internal int ContentWidth { get { return Math.Max(1, ClientSize.Width - ScrollbarGutter); } }
        internal bool CanScroll { get { return extent > ClientSize.Height; } }

        internal int ScrollOffset
        {
            get { return -content.AutoScrollPosition.Y; }
            set {
                content.AutoScrollPosition = new Point(0, Math.Max(0, Math.Min(value, extent - ClientSize.Height)));
                UpdateRange(false);
            }
        }

        internal void SetExtent(int height, float scale)
        {
            extent = height;
            this.scale = scale;
            ArrangeViewport();
        }

        internal void Reveal(Control active)
        {
            content.ScrollControlIntoView(active);
            UpdateRange(false);
        }

        private void ContentMoved(object sender, EventArgs e) { UpdateRange(false); }

        private void UpdateRange(bool userScrolled)
        {
            if (bar == null || arranging) return;
            bar.UpdateRange(new ScrollRange(ScrollOffset, extent, ClientSize.Height));
            if (userScrolled) bar.Reveal();
        }

        protected override void OnSizeChanged(EventArgs e)
        {
            base.OnSizeChanged(e);
            ArrangeViewport();
        }

        private void ArrangeViewport()
        {
            if (bar == null || arranging) return;
            arranging = true;
            try {
                // Preserve the native scroll range and focus behavior. The
                // surrounding panel clips the system scrollbar off the edge.
                content.SetBounds(0, 0, ClientSize.Width + FadingScrollBar.NativeOverhang(scale), ClientSize.Height);
                content.AutoScrollMinSize = new Size(0, extent);
                bar.Arrange(new Rectangle(ContentWidth, 0, ScrollbarGutter, ClientSize.Height), scale);
                TabStop = CanScroll;
            } finally { arranging = false; }
            UpdateRange(false);
        }

        protected override void OnBackColorChanged(EventArgs e)
        {
            base.OnBackColorChanged(e);
            if (content != null) content.BackColor = BackColor;
            if (bar != null) bar.BackColor = BackColor;
        }

        protected override void OnMouseWheel(MouseEventArgs e) { content.RouteWheel(e); }

        protected override void OnGotFocus(EventArgs e)
        {
            base.OnGotFocus(e);
            bar.Reveal();
        }

        protected override bool ProcessCmdKey(ref Message message, Keys key)
        {
            var form = FindForm();
            if (!CanScroll || (form != null && form.ActiveControl is TextBoxBase)) return base.ProcessCmdKey(ref message, key);
            int step = Math.Max(1, ClientSize.Height - (int)Math.Round(24 * scale));
            if (key == Keys.PageDown) ScrollOffset += step;
            else if (key == Keys.PageUp) ScrollOffset -= step;
            else if (Focused && key == Keys.Home) ScrollOffset = 0;
            else if (Focused && key == Keys.End) ScrollOffset = extent;
            else if (Focused && key == Keys.Up) ScrollOffset -= (int)Math.Round(24 * scale);
            else if (Focused && key == Keys.Down) ScrollOffset += (int)Math.Round(24 * scale);
            else return base.ProcessCmdKey(ref message, key);
            bar.Reveal();
            return true;
        }
    }
}
