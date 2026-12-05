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
        private Size pendingDpiMoveSize;
        private bool applyingPlacement;
        private Screen dragDisplay;
        private Size dragSize;
        private UiMotion displaySizeMotion;

        private void BeginWindowMove()
        {
            StopDisplaySizeMotion();
            movingTo = null;
            pendingDpiMoveSize = Size.Empty;
            dragDisplay = null;
            if (!startupPositioned || !IsHandleCreated || WindowState != FormWindowState.Normal) return;
            dragDisplay = Screen.FromHandle(Handle);
            dragSize = Size;
        }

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
                pendingDpiMoveSize = Size.Empty;
                dragDisplay = null;
                return;
            }
            if (dragDisplay != null) return;
            var target = Screen.FromRectangle(new Rectangle(new Point(position.X, position.Y), Size));
            // The HWND can already be on the destination before Windows finishes
            // asking for its scaled size. Keep answering from the original plan.
            if (!pendingDpiMoveSize.IsEmpty && movingTo != null && target.DeviceName == movingTo.DeviceName) return;
            movingTo = target.DeviceName == Screen.FromHandle(Handle).DeviceName ? null : target;
            pendingDpiMoveSize = Size.Empty;
        }

        private bool PrepareMonitorDpi(float scale, IntPtr sizePointer)
        {
            if (applyingPlacement || pendingWakePlacement != null || scale <= 0 ||
                !resizeStartSize.IsEmpty || WindowState != FormWindowState.Normal) return false;
            var size = dragDisplay != null ? dragSize : pendingDpiMoveSize;
            if (size.IsEmpty) {
                if (movingTo == null) return false;
                var remembered = monitorSizes.Find(movingTo, settings.Mode);
                size = WindowModes.SizeForDisplay(Size, remembered, scale, movingTo.WorkingArea.Size);
            }
            pendingDpiMoveSize = size;
            // Windows uses this size to compute the suggested rectangle and hold
            // the same point under the pointer throughout its native move loop.
            Marshal.WriteInt32(sizePointer, size.Width);
            Marshal.WriteInt32(sizePointer, sizeof(int), size.Height);
            return true;
        }

        private void CompleteSameDpiMove()
        {
            if (movingTo == null || !pendingDpiMoveSize.IsEmpty || applyingPlacement) return;
            var target = movingTo;
            movingTo = null;
            if (target.DeviceName != Screen.FromHandle(Handle).DeviceName) return;
            var remembered = monitorSizes.Find(target, settings.Mode);
            var size = WindowModes.SizeForDisplay(Size, remembered, dpiScale, target.WorkingArea.Size);
            if (size != Size)
                SetWindowBounds(WakePlacement.Fit(new Rectangle(Location, size), target.WorkingArea), size);
        }

        private bool CompleteWindowMove(bool wasSizing)
        {
            var source = dragDisplay;
            dragDisplay = null;
            movingTo = null;
            pendingDpiMoveSize = Size.Empty;
            if (wasSizing || source == null || !Visible || WindowState != FormWindowState.Normal) return false;
            var target = Screen.FromHandle(Handle);
            if (source.DeviceName == target.DeviceName) return false;
            var before = Bounds;
            var area = target.WorkingArea;
            var remembered = monitorSizes.Find(target, settings.Mode);
            var size = WindowModes.SizeForDisplay(before.Size, remembered, WindowDpi.Scale(this), area.Size);
            if (size == before.Size) return false;
            var destination = WakePlacement.Fit(new Rectangle(before.Location, size), area);
            var last = before;
            int version = wakeVersion;
            displaySizeMotion = new UiMotion(this, progress => {
                if (quitting || !Visible || WindowState != FormWindowState.Normal || ModalOpen ||
                    version != wakeVersion || Bounds != last) {
                    StopDisplaySizeMotion();
                    return;
                }
                var next = new Rectangle(Blend(before.X, destination.X, progress), Blend(before.Y, destination.Y, progress),
                    Blend(before.Width, destination.Width, progress), Blend(before.Height, destination.Height, progress));
                SetWindowBounds(next, next.Size);
                last = Bounds;
                if (progress >= 1f) {
                    StopDisplaySizeMotion();
                    SaveBounds();
                    WriteHealth();
                }
            });
            displaySizeMotion.To(1f, 180);
            return true;
        }

        private static int Blend(int from, int to, float progress)
        {
            return (int)Math.Round(from + (to - from) * (double)progress);
        }

        private void StopDisplaySizeMotion()
        {
            if (displaySizeMotion == null) return;
            displaySizeMotion.Dispose();
            displaySizeMotion = null;
        }

        private void RememberWindowSize(bool replace)
        {
            if (!startupPositioned || !IsHandleCreated || WindowState != FormWindowState.Normal || settings == null) return;
            try { monitorSizes.Remember(Screen.FromHandle(Handle), settings.Mode, Size, WindowDpi.Scale(this), replace); }
            catch (Exception error) { if (!Preferences.IsStorageFailure(error)) throw; }
        }
    }
}
