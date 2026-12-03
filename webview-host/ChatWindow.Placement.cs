using System;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Windows.Forms;

namespace DeepSeekFloat
{
    internal sealed partial class ChatWindow
    {
        private const int WindowPositionChanging = 0x46, WindowPositionChanged = 0x47, GetDpiScaledSize = 0x2e4;
        private const uint NoSize = 0x1, NoMove = 0x2;

        [StructLayout(LayoutKind.Sequential)]
        private struct WindowPosition
        {
            internal IntPtr Window, InsertAfter;
            internal int X, Y, Width, Height;
            internal uint Flags;
        }

        private readonly MonitorWindowSizes monitorSizes = new MonitorWindowSizes();
        private Screen movingTo;
        private bool awaitingMoveDpi, applyingPlacement;

        private void TrackMonitorMove(IntPtr pointer)
        {
            if (applyingPlacement || pendingWakePlacement != null || !startupPositioned ||
                WindowState != FormWindowState.Normal || !resizeStartSize.IsEmpty) return;
            var position = (WindowPosition)Marshal.PtrToStructure(pointer, typeof(WindowPosition));
            if ((position.Flags & NoMove) != 0) return;
            // A window-manager command which also sets a different size (such
            // as Snap) owns that rectangle. Track only a move of the current size.
            if ((position.Flags & NoSize) == 0 && (position.Width != Width || position.Height != Height)) {
                movingTo = null;
                awaitingMoveDpi = false;
                return;
            }
            var target = Screen.FromRectangle(new Rectangle(new Point(position.X, position.Y), Size));
            movingTo = target.DeviceName == Screen.FromHandle(Handle).DeviceName ? null : target;
            awaitingMoveDpi = false;
        }

        private bool PrepareMonitorDpi(float scale, IntPtr sizePointer)
        {
            if (movingTo == null || applyingPlacement || scale <= 0) return false;
            awaitingMoveDpi = true;
            var remembered = monitorSizes.Find(movingTo, settings.Mode);
            float previousScale = WindowDpi.Scale(this);
            var logical = remembered ?? new SizeF(Width / previousScale, Height / previousScale);
            var area = movingTo.WorkingArea.Size;
            var size = WindowModes.FitSize(logical, scale, area);
            if (!remembered.HasValue && logical.Width * scale <= area.Width && logical.Height * scale <= area.Height)
                return false;
            // Windows uses this size to compute the suggested rectangle and hold
            // the same point under the pointer throughout its native move loop.
            Marshal.WriteInt32(sizePointer, size.Width);
            Marshal.WriteInt32(sizePointer, sizeof(int), size.Height);
            return true;
        }

        private void CompleteSameDpiMove()
        {
            if (movingTo == null || awaitingMoveDpi || applyingPlacement) return;
            var target = movingTo;
            movingTo = null;
            if (target.DeviceName != Screen.FromHandle(Handle).DeviceName) return;
            var remembered = monitorSizes.Find(target, settings.Mode);
            var logical = remembered ?? new SizeF(Width / dpiScale, Height / dpiScale);
            var size = WindowModes.FitSize(logical, dpiScale, target.WorkingArea.Size);
            if (size != Size)
                SetWindowBounds(WakePlacement.Fit(new Rectangle(Location, size), target.WorkingArea), size);
        }

        private void RememberWindowSize(bool replace)
        {
            if (!startupPositioned || !IsHandleCreated || WindowState != FormWindowState.Normal || settings == null) return;
            try { monitorSizes.Remember(Screen.FromHandle(Handle), settings.Mode, Size, WindowDpi.Scale(this), replace); }
            catch (Exception error) { if (!Preferences.IsStorageFailure(error)) throw; }
        }
    }
}
