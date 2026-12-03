using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Runtime.Serialization;
using System.Runtime.Serialization.Json;
using System.Text;
using System.Windows.Forms;

namespace DeepSeekFloat
{
    internal sealed class MonitorWindowSizes
    {
        internal const string FileName = "monitor-window-sizes.json";
        private const int MonitorInterfaceName = 1;

        [DataContract]
        private sealed class Dimensions
        {
            [DataMember] internal float Width;
            [DataMember] internal float Height;
            internal SizeF Size { get { return new SizeF(Width, Height); } }
            internal bool Valid { get { return Width > 0 && Width <= 32768 && Height > 0 && Height <= 32768; } }
        }

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        private struct DisplayDevice
        {
            internal int Size;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] internal string Name;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] internal string Description;
            internal int Flags;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] internal string Id;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] internal string Key;
        }

        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        private static extern bool EnumDisplayDevices(string device, uint index, ref DisplayDevice info, uint flags);

        private readonly Dictionary<string, Dimensions> sizes;
        private readonly DataContractJsonSerializer serializer =
            new DataContractJsonSerializer(typeof(Dictionary<string, Dimensions>));
        private bool dirty;

        internal MonitorWindowSizes()
        {
            sizes = new Dictionary<string, Dimensions>(StringComparer.OrdinalIgnoreCase);
            try {
                using (var stream = new MemoryStream(Encoding.UTF8.GetBytes(Preferences.ReadCatalog(FileName)))) {
                    var saved = serializer.ReadObject(stream) as Dictionary<string, Dimensions>;
                    if (saved == null) return;
                    foreach (var entry in saved)
                        if (entry.Value != null && entry.Value.Valid) sizes[entry.Key] = entry.Value;
                }
            } catch (Exception error) {
                if (!Preferences.IsStorageFailure(error) && !(error is SerializationException) &&
                    !(error is ArgumentException) && !(error is InvalidDataException)) throw;
            }
        }

        private static string Prefix(string mode) { return mode == "reading" ? "reading:" : "compact:"; }

        private static string Key(Screen screen, string mode)
        {
            var device = new DisplayDevice { Size = Marshal.SizeOf(typeof(DisplayDevice)) };
            var identity = EnumDisplayDevices(screen.DeviceName, 0, ref device, MonitorInterfaceName) &&
                !String.IsNullOrEmpty(device.Id) ? device.Id : screen.DeviceName;
            return Prefix(mode) + identity;
        }

        internal SizeF? Find(Screen screen, string mode, bool anyDisplay = false)
        {
            Dimensions found;
            if (sizes.TryGetValue(Key(screen, mode), out found)) return found.Size;
            if (!anyDisplay) return null;
            var fallback = sizes.FirstOrDefault(entry => entry.Key.StartsWith(Prefix(mode), StringComparison.OrdinalIgnoreCase));
            return fallback.Value == null ? (SizeF?)null : fallback.Value.Size;
        }

        internal void Remember(Screen screen, string mode, Size size, float scale, bool replace)
        {
            if (size.Width <= 0 || size.Height <= 0 || scale <= 0) return;
            string key = Key(screen, mode);
            var desired = new Dimensions { Width = size.Width / scale, Height = size.Height / scale };
            if (!desired.Valid) return;
            Dimensions existing;
            if (!sizes.TryGetValue(key, out existing) || (replace && existing.Size != desired.Size)) {
                sizes[key] = desired;
                dirty = true;
            }
            if (!dirty) return;
            using (var stream = new MemoryStream()) {
                serializer.WriteObject(stream, sizes);
                Preferences.Write(FileName, Encoding.UTF8.GetString(stream.ToArray()));
                dirty = false;
            }
        }
    }
}
