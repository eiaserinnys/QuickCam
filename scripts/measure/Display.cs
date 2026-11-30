using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;

// CI 러너의 화면 해상도, 위치, 배율을 바꾼다. 배율은 윈도우 설정 앱이 쓰는
// 비공개 DisplayConfig 형식(-3 읽기, -4 쓰기)이라 로그오프 없이 바로 적용된다.
public static class Display
{
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct DisplayDevice
    {
        public int cb;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string DeviceName;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string DeviceString;
        public int StateFlags;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string DeviceID;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string DeviceKey;
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct DevMode
    {
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string dmDeviceName;
        public ushort dmSpecVersion, dmDriverVersion, dmSize, dmDriverExtra;
        public uint dmFields;
        public int dmPositionX, dmPositionY;
        public uint dmDisplayOrientation, dmDisplayFixedOutput;
        public short dmColor, dmDuplex, dmYResolution, dmTTOption, dmCollate;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string dmFormName;
        public ushort dmLogPixels;
        public uint dmBitsPerPel, dmPelsWidth, dmPelsHeight, dmDisplayFlags, dmDisplayFrequency;
        public uint dmICMMethod, dmICMIntent, dmMediaType, dmDitherType, dmReserved1, dmReserved2;
        public uint dmPanningWidth, dmPanningHeight;
    }

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern bool EnumDisplayDevicesW(string device, uint index, ref DisplayDevice info, uint flags);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern bool EnumDisplaySettingsW(string device, int mode, ref DevMode devMode);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern int ChangeDisplaySettingsExW(string device, ref DevMode devMode, IntPtr hwnd, uint flags, IntPtr param);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "ChangeDisplaySettingsExW")]
    static extern int ApplyDisplaySettings(string device, IntPtr devMode, IntPtr hwnd, uint flags, IntPtr param);
    [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] static extern int GetDisplayConfigBufferSizes(uint flags, out uint paths, out uint modes);
    [DllImport("user32.dll")]
    static extern int QueryDisplayConfig(uint flags, ref uint pathCount, byte[] paths, ref uint modeCount, byte[] modes, IntPtr topology);
    [DllImport("user32.dll")] static extern int DisplayConfigGetDeviceInfo(byte[] packet);
    [DllImport("user32.dll")] static extern int DisplayConfigSetDeviceInfo(byte[] packet);

    const int Attached = 1;
    const int Primary = 4;
    static readonly int[] Scales = { 100, 125, 150, 175, 200, 225, 250, 300, 350, 400, 450, 500 };

    public class Screen
    {
        public string Name;
        public string Adapter;
        public bool Primary;
        public bool Attached;
        public int X, Y, Width, Height, Scale, MaxScale;
        public override string ToString()
        {
            return string.Format("{0} [{1}] attached={2} primary={3} {4},{5} {6}x{7} scale={8} max={9}",
                Name, Adapter, Attached, Primary, X, Y, Width, Height, Scale, MaxScale);
        }
    }

    public static void Aware()
    {
        SetProcessDpiAwarenessContext(new IntPtr(-4));
    }

    public static List<Screen> List()
    {
        var screens = new List<Screen>();
        for (uint index = 0; ; index++)
        {
            var device = new DisplayDevice();
            device.cb = Marshal.SizeOf(typeof(DisplayDevice));
            if (!EnumDisplayDevicesW(null, index, ref device, 0)) break;
            var screen = new Screen
            {
                Name = device.DeviceName,
                Adapter = device.DeviceString,
                Attached = (device.StateFlags & Attached) != 0,
                Primary = (device.StateFlags & Primary) != 0,
            };
            if (screen.Attached)
            {
                var mode = NewMode();
                EnumDisplaySettingsW(screen.Name, -1, ref mode);
                screen.X = mode.dmPositionX;
                screen.Y = mode.dmPositionY;
                screen.Width = (int)mode.dmPelsWidth;
                screen.Height = (int)mode.dmPelsHeight;
                int[] scale = ReadScale(screen.Name);
                if (scale != null)
                {
                    screen.Scale = scale[0];
                    screen.MaxScale = scale[1];
                }
            }
            screens.Add(screen);
        }
        return screens;
    }

    static DevMode NewMode()
    {
        var mode = new DevMode();
        mode.dmSize = (ushort)Marshal.SizeOf(typeof(DevMode));
        return mode;
    }

    // 해상도와 가상 데스크톱 위치를 정한다. 붙어 있지 않은 화면은 붙인다.
    public static int Place(string name, int x, int y, int width, int height)
    {
        var mode = NewMode();
        mode.dmFields = 0x20 | 0x80000 | 0x100000;
        mode.dmPositionX = x;
        mode.dmPositionY = y;
        mode.dmPelsWidth = (uint)width;
        mode.dmPelsHeight = (uint)height;
        int staged = ChangeDisplaySettingsExW(name, ref mode, IntPtr.Zero, 0x1 | 0x10000000, IntPtr.Zero);
        int applied = ApplyDisplaySettings(null, IntPtr.Zero, IntPtr.Zero, 0, IntPtr.Zero);
        return staged != 0 ? staged : applied;
    }

    // GDI 이름(\\.\DISPLAYn)에 해당하는 어댑터 LUID와 source id(12바이트).
    static byte[] Source(string name)
    {
        uint pathCount, modeCount;
        if (GetDisplayConfigBufferSizes(2, out pathCount, out modeCount) != 0) return null;
        var paths = new byte[pathCount * 72];
        var modes = new byte[modeCount * 64];
        if (QueryDisplayConfig(2, ref pathCount, paths, ref modeCount, modes, IntPtr.Zero) != 0) return null;
        for (int i = 0; i < pathCount; i++)
        {
            var packet = new byte[20 + 64];
            Header(packet, 1, paths, i * 72);
            if (DisplayConfigGetDeviceInfo(packet) != 0) continue;
            var found = System.Text.Encoding.Unicode.GetString(packet, 20, 64).TrimEnd('\0');
            int end = found.IndexOf('\0');
            if (end >= 0) found = found.Substring(0, end);
            if (found == name)
            {
                var source = new byte[12];
                Array.Copy(paths, i * 72, source, 0, 12);
                return source;
            }
        }
        return null;
    }

    static void Header(byte[] packet, int type, byte[] source, int offset)
    {
        BitConverter.GetBytes(type).CopyTo(packet, 0);
        BitConverter.GetBytes(packet.Length).CopyTo(packet, 4);
        Array.Copy(source, offset, packet, 8, 12);
    }

    // { 지금 배율, 고를 수 있는 가장 큰 배율, 권장 배율의 자리 }
    static int[] ReadScale(string name)
    {
        var source = Source(name);
        if (source == null) return null;
        var packet = new byte[32];
        Header(packet, -3, source, 0);
        if (DisplayConfigGetDeviceInfo(packet) != 0) return null;
        int min = BitConverter.ToInt32(packet, 20);
        int current = BitConverter.ToInt32(packet, 24);
        int max = BitConverter.ToInt32(packet, 28);
        int recommended = Math.Abs(min);
        current = Math.Max(min, Math.Min(max, current));
        return new[] { Scales[recommended + current], Scales[recommended + max], recommended };
    }

    public static int SetScale(string name, int percent)
    {
        var scale = ReadScale(name);
        var source = Source(name);
        if (scale == null || source == null) return -1;
        var packet = new byte[24];
        Header(packet, -4, source, 0);
        BitConverter.GetBytes(Array.IndexOf(Scales, percent) - scale[2]).CopyTo(packet, 20);
        return DisplayConfigSetDeviceInfo(packet);
    }
}
