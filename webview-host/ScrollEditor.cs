using System;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Windows.Forms;

namespace DeepSeekFloat
{
    internal sealed class ScrollEditor : EditorTextBox
    {
        private const int VerticalBar = 1, ScrollPageRangePosition = 7;
        private const int WmPaint = 0x000f, WmMouseWheel = 0x020a, WmKeyDown = 0x0100, WmVScroll = 0x0115;
        private const int EmLineScroll = 0x00b6;

        [StructLayout(LayoutKind.Sequential)]
        private struct ScrollInfo
        {
            internal int Size, Mask, Min, Max, Page, Position, TrackPosition;
        }

        [DllImport("user32.dll")]
        private static extern bool GetScrollInfo(IntPtr handle, int bar, ref ScrollInfo info);

        internal event Action<ScrollRange, bool> ScrollChanged;

        internal ScrollEditor()
        {
            Multiline = true;
            ReadOnly = true;
            ScrollBars = ScrollBars.Vertical;
        }

        internal ScrollRange Range
        {
            get {
                var info = new ScrollInfo { Size = Marshal.SizeOf(typeof(ScrollInfo)), Mask = ScrollPageRangePosition };
                if (!IsHandleCreated || !GetScrollInfo(Handle, VerticalBar, ref info) || info.Page <= 0)
                    return new ScrollRange();
                return new ScrollRange(info.Position - info.Min, info.Max - info.Min + 1, info.Page);
            }
        }

        internal void Seek(int value)
        {
            Native.SendMessage(Handle, EmLineScroll, IntPtr.Zero, new IntPtr(value - Range.Offset));
        }

        internal void RouteWheel(int delta)
        {
            Native.SendMessage(Handle, WmMouseWheel, new IntPtr(delta << 16), IntPtr.Zero);
        }

        protected override void WndProc(ref Message message)
        {
            base.WndProc(ref message);
            if (ScrollChanged == null) return;
            bool interaction = message.Msg == WmMouseWheel || message.Msg == WmKeyDown || message.Msg == WmVScroll;
            if (interaction || message.Msg == WmPaint || message.Msg == EmLineScroll)
                ScrollChanged(Range, interaction);
        }
    }

    // Clip the native chrome at its client boundary so EDIT keeps wrapping,
    // selection and keyboard navigation in the visible part of the field.
    internal sealed class EditorScrollViewport : Panel
    {
        private readonly ScrollEditor editor;
        private readonly Panel clip = new Panel { TabStop = false };
        private readonly FadingScrollBar bar;

        internal EditorScrollViewport(ScrollEditor editor)
        {
            this.editor = editor;
            TabStop = false;
            clip.Controls.Add(editor);
            Controls.Add(clip);
            bar = new FadingScrollBar(editor.Seek);
            Controls.Add(bar);
            bar.MouseWheel += delegate(object sender, MouseEventArgs e) { editor.RouteWheel(e.Delta); };
            editor.ScrollChanged += bar.UpdateRange;
            editor.HandleCreated += delegate { ArrangeEditor(); };
        }

        internal void Arrange(Rectangle bounds, float scale)
        {
            Bounds = bounds;
            int gutter = Math.Min(Width, FadingScrollBar.HitWidth(scale));
            clip.SetBounds(0, 0, Math.Max(1, Width - gutter), Height);
            bar.Arrange(new Rectangle(Width - gutter, 0, gutter, Height), scale);
            ArrangeEditor();
        }

        private void ArrangeEditor()
        {
            editor.ClientSize = clip.ClientSize;
            bar.UpdateRange(editor.Range);
        }
    }
}
