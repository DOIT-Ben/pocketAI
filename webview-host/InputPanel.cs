using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Windows.Forms;

namespace DeepSeekFloat
{
    // The native editor owns the caret, IME, and selection. The panel owns
    // the outline, padding, and placeholder for every native input surface.
    internal sealed class InputPanel : Panel
    {
        private readonly EditorTextBox editor;
        private readonly EditorScrollViewport scrollViewport;
        private readonly Label hint;
        private readonly int horizontalInset, verticalInset;
        private float scale;

        internal bool Accent { get { return editor.Focused && editor.Enabled; } }

        internal string Placeholder
        {
            set {
                if (hint == null) throw new InvalidOperationException("This field has no placeholder.");
                hint.Text = value;
                editor.AccessibleDescription = value;
                RefreshState();
            }
        }

        internal InputPanel(EditorTextBox editor, float scale, string placeholder = null, int horizontalInset = 8, int verticalInset = 6)
        {
            this.editor = editor;
            this.scale = scale;
            this.horizontalInset = horizontalInset;
            this.verticalInset = verticalInset;
            SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer | ControlStyles.ResizeRedraw, true);
            BackColor = PanelTheme.Back;
            Font = PanelTheme.CompactFont();
            TabStop = false;
            Cursor = editor.Cursor;

            editor.BorderStyle = BorderStyle.None;
            editor.ForeColor = PanelTheme.Ink;
            var longText = editor as ScrollEditor;
            if (longText != null) {
                scrollViewport = new EditorScrollViewport(longText);
                Controls.Add(scrollViewport);
            } else Controls.Add(editor);
            editor.GotFocus += delegate { RefreshState(); };
            editor.LostFocus += delegate { RefreshState(); };
            editor.EnabledChanged += delegate { RefreshState(); };
            editor.FontChanged += delegate { ArrangeEditor(); };

            if (placeholder != null) {
                hint = new Label { AutoEllipsis = true, BackColor = BackColor, ForeColor = PanelTheme.Muted,
                    TextAlign = ContentAlignment.MiddleLeft, UseMnemonic = false };
                hint.Click += delegate { editor.Focus(); };
                Controls.Add(hint);
                hint.BringToFront();
                editor.TextChanged += delegate { RefreshState(); };
                Placeholder = placeholder;
            }
            ArrangeEditor();
        }

        private void RefreshState()
        {
            if (hint != null)
                hint.Visible = !editor.Focused && editor.TextLength == 0 && hint.Text.Length > 0;
            Invalidate();
        }

        protected override void OnClick(EventArgs e)
        {
            editor.Focus();
            base.OnClick(e);
        }

        protected override void OnBackColorChanged(EventArgs e)
        {
            base.OnBackColorChanged(e);
            if (editor != null) editor.BackColor = BackColor;
            if (hint != null) hint.BackColor = BackColor;
        }

        protected override bool ScaleChildren { get { return false; } }

        protected override void ScaleControl(SizeF factor, BoundsSpecified specified)
        {
            scale *= factor.Width;
            base.ScaleControl(factor, specified);
            ArrangeEditor();
        }

        protected override void OnSizeChanged(EventArgs e)
        {
            base.OnSizeChanged(e);
            ArrangeEditor();
        }

        private void ArrangeEditor()
        {
            if (editor == null) return;
            int x = (int)Math.Round(horizontalInset * scale);
            int y = editor.Multiline ? (int)Math.Round(verticalInset * scale) : Math.Max(0, (Height - editor.PreferredHeight) / 2);
            int height = editor.Multiline ? Math.Max(1, Height - 2 * y) : editor.PreferredHeight;
            int width = Math.Max(1, Width - 2 * x);
            if (scrollViewport != null) scrollViewport.Arrange(new Rectangle(x, y, width, height), scale);
            else editor.SetBounds(x, y, width, height);
            if (hint != null) hint.SetBounds(x, y, editor.Width, Math.Min(height, editor.PreferredHeight));
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            var g = e.Graphics;
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.Clear(Parent == null ? PanelTheme.Back : Parent.BackColor);
            using (var shape = PanelTheme.Rounded(new RectangleF(0, 0, Width, Height), PanelTheme.ControlRadius * scale))
            using (var brush = new SolidBrush(BackColor)) g.FillPath(brush, shape);
            float stroke = (Accent ? 2f : 1f) * scale;
            using (var shape = PanelTheme.Rounded(new RectangleF(stroke / 2, stroke / 2, Math.Max(1, Width - stroke), Math.Max(1, Height - stroke)), PanelTheme.ControlRadius * scale))
            using (var pen = new Pen(Accent ? PanelTheme.Accent : PanelTheme.InputBorder, stroke)) g.DrawPath(pen, shape);
        }
    }
}
