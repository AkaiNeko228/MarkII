// Real memory timings. LibreHardwareMonitor only reports the JEDEC minimum times of the
// SPD, which are not what a kit with XMP/EXPO runs at. This adds, read-only:
//   "MemoryController"  timings in use, in clocks (AMD Zen registers, or Intel MCHBAR through
//                       PawnIO's signed IntelMCHBAR module, which only maps the window to read)
//   "MemoryProfile"     the XMP / EXPO profiles stored in each module (ns and volts)
//   "MemoryPmic"        the voltage each DDR5 module is set to make (its power chip, the PMIC)
using System.Runtime.InteropServices;
using System.Runtime.Intrinsics.X86;
using System.Text;
using Microsoft.Win32.SafeHandles;
using LibreHardwareMonitor.Hardware;
using LibreHardwareMonitor.PawnIo;
using RAMSPDToolkit.I2CSMBus;
using RAMSPDToolkit.SPD;
using RAMSPDToolkit.SPD.Interop.Shared;

record Reading(string Type, string Name, double Value);
record Extra(string Type, string Name, string Id, List<Reading> Sensors);

sealed class MemoryInfo
{
    readonly List<Extra> _live = [];
    readonly List<Extra> _profiles = [];
    bool _profilesRead;

    public IEnumerable<Extra> All => _live.Concat(_profiles);

    public MemoryInfo(Computer pc)
    {
        var cpu = pc.Hardware.FirstOrDefault(h => h.HardwareType == HardwareType.Cpu)?.Identifier.ToString() ?? "";
        try
        {
            if (cpu.StartsWith("/amdcpu")) ReadZen();
            else if (cpu.StartsWith("/intelcpu")) ReadIntel();
        }
        catch { }
    }

    /// The library may find the modules a few seconds after it opens, so this is called
    /// before each sample until they are there. The profiles never change: read once.
    public void Update(Computer pc)
    {
        if (_profilesRead || !pc.Hardware.Any(h => h.Identifier.ToString().StartsWith("/memory/dimm"))) return;
        _profilesRead = true;
        foreach (var bus in SMBusManager.RegisteredSMBuses)
            for (byte a = SPDConstants.SPD_BEGIN; a <= SPDConstants.SPD_END; a++)
                try
                {
                    var spd = new SPDDetector(bus, a).Accessor;
                    if (spd is DDR5Accessor) { Ddr5(spd); Pmic(bus, a, spd.Index); }
                    else if (spd is DDR4Accessor) Ddr4(spd);
                    spd?.At(0); // back to the first SPD page, where the BIOS expects it
                }
                catch { }
    }

    // ---------------------------------------------------------------- timings in use (AMD Zen)
    void ReadZen()
    {
        var smn = new AmdFamily17();
        using var pci = new Mutex(false, @"Global\Access_PCI");
        bool held = false;
        try
        {
            try { held = pci.WaitOne(2000); } catch (AbandonedMutexException) { held = true; }
            if (!held) return;
            for (uint ch = 0; ch < 8; ch++)
            {
                uint R(uint reg) => smn.ReadSmn(ch << 20 | reg);
                bool on = (R(0x50DF0) >> 19 & 1) == 0 && ((R(0x50000) & 1) == 1 || (R(0x50008) & 1) == 1);
                if (!on) continue;
                uint t1 = R(0x50204), t2 = R(0x50208);
                uint cl = t1 & 0x3F, ras = t1 >> 8 & 0x7F, rcd = t1 >> 16 & 0x3F, rp = t2 >> 16 & 0x3F;
                if (cl < 5 || rcd < 5 || rp < 5 || ras < 10) continue;
                // 1 = DDR5, 3 = LPDDR5. Unused refresh registers keep their reset value.
                bool ddr5 = (R(0x50100) & 1) == 1;
                uint[] rfc = ddr5 ? [R(0x50260), R(0x50264), R(0x50268), R(0x5026C)] : [R(0x50260), R(0x50264)];
                uint v = rfc.FirstOrDefault(x => x != 0 && x != (ddr5 ? 0x00C00138u : 0x21060138u));
                v = v == 0 ? rfc[0] : v;
                List<Reading> s = [new("Timing", "CL", cl), new("Timing", "tRCD", rcd), new("Timing", "tRP", rp), new("Timing", "tRAS", ras)];
                uint trfc = ddr5 ? v & 0xFFFF : v & 0x7FF;
                if (trfc > 0) s.Add(new("Timing", "tRFC", trfc));
                _live.Add(new("MemoryController", "AMD", "/memctl/0", s));
                return;
            }
        }
        finally
        {
            if (held) pci.ReleaseMutex();
            smn.Close();
        }
    }

    // ---------------------------------------------------------------- timings in use (Intel)
    // Register layouts per memory controller generation (offsets as documented by memtest86+).
    enum Imc { None, Skylake, RocketLake, AlderLake, MeteorLake }

    static Imc IntelImc()
    {
        if (!X86Base.IsSupported) return Imc.None;
        uint eax = (uint)X86Base.CpuId(1, 0).Eax;
        if ((eax >> 8 & 0xF) != 6) return Imc.None;
        uint model = (eax >> 4 & 0xF) | (eax >> 12 & 0xF0);
        return model switch
        {
            0x5E or 0x9E or 0xA5 => Imc.Skylake,           // 6th to 10th gen desktop and H
            0xA7 => Imc.RocketLake,                         // 11th gen desktop
            0x97 or 0x9A or 0xB7 or 0xBA or 0xBF => Imc.AlderLake, // 12th to 14th gen
            0xAA or 0xC5 or 0xC6 or 0xBD or 0xCC => Imc.MeteorLake, // Core Ultra
            _ => Imc.None,
        };
    }

    void ReadIntel()
    {
        var imc = IntelImc();
        if (imc == Imc.None) return;
        using var asm = typeof(MemoryInfo).Assembly.GetManifestResourceStream("IntelMCHBAR.bin");
        if (asm == null) return;
        using var bin = new MemoryStream();
        asm.CopyTo(bin);
        using var mod = PawnModule.Load(bin.ToArray());
        if (mod == null) return;
        uint R(uint off) => mod.ReadDword(off) ?? 0xFFFFFFFF;

        uint cl, rcd, rp, ras, rfc = 0;
        if (imc is Imc.Skylake or Imc.RocketLake)
        {
            // second channel when the first has no DIMM
            uint o = (R(0x500C) & 0x003F003F) != 0 ? 0u : 0x400u;
            uint pre = R(0x4000 + o);
            cl = R(0x4070 + o) >> 16 & 0x1F;
            rp = rcd = pre & 0x3F; // one setting for both on these controllers
            ras = imc == Imc.Skylake ? pre >> 8 & 0x7F : pre >> 9 & 0x7F;
            if (imc == Imc.Skylake)
            {
                // refresh register: tREFI in the low 16 bits, tRFC above it
                uint rf = R(0x423C + o);
                if ((rf & 0xFFFF) > 1000) rfc = rf >> 16 & 0x3FF;
            }
        }
        else
        {
            // second controller when the first has no DIMM (all ones = absent)
            uint o = R(0xD80C) != 0xFFFFFFFF && (R(0xD80C) & 0x007F007F) != 0 ? 0u : 0x10000u;
            if (imc == Imc.MeteorLake && (R(o + 0xD80C) & 0x007F007F) == 0 && (R(o + 0xD810) & 0x007F007F) != 0) o += 0x800;
            cl = R(0xE070 + o) >> 16 & 0x7F;
            rp = R(0xE000 + o) & 0xFF;
            if (imc == Imc.AlderLake)
            {
                uint act = R(0xE004 + o);
                ras = act >> 10 & 0x1FF;
                rcd = act >> 19 & 0xFF;
            }
            else
            {
                ras = R(0xE004 + o) >> 13 & 0x1FF;
                rcd = R(0xE138 + o) >> 22 & 0xFF;
            }
        }
        if (cl is < 5 or > 80 || rcd is < 5 or > 120 || rp is < 5 or > 120 || ras is < 10 or > 255) return;
        _live.Add(new("MemoryController", "Intel", "/memctl/0",
            [new("Timing", "CL", cl), new("Timing", "tRCD", rcd), new("Timing", "tRP", rp), new("Timing", "tRAS", ras),
             .. rfc is >= 50 and <= 1023 ? [new Reading("Timing", "tRFC", rfc)] : Array.Empty<Reading>()]));
    }

    /// A PawnIO module loaded from bytes. PawnIO only runs modules signed by its author; this
    /// one maps the memory controller window and has no write function.
    sealed class PawnModule : IDisposable
    {
        const uint Dev = 41394u << 16;
        const uint LoadBinary = Dev | 0x821 << 2, Execute = Dev | 0x841 << 2;
        readonly SafeFileHandle _h;
        PawnModule(SafeFileHandle h) => _h = h;

        [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
        static extern SafeFileHandle CreateFileW(string name, uint access, uint share, IntPtr sa, uint disposition, uint flags, IntPtr template);

        [DllImport("kernel32.dll", SetLastError = true)]
        static extern bool DeviceIoControl(SafeFileHandle h, uint code, byte[] inBuf, int inSize, byte[]? outBuf, int outSize, out int returned, IntPtr overlapped);

        public static PawnModule? Load(byte[] bin)
        {
            var h = CreateFileW(@"\\?\GLOBALROOT\Device\PawnIO", 0xC0000000, 3, IntPtr.Zero, 3, 0, IntPtr.Zero);
            if (h.IsInvalid) return null;
            if (DeviceIoControl(h, LoadBinary, bin, bin.Length, null, 0, out _, IntPtr.Zero)) return new PawnModule(h);
            h.Dispose();
            return null;
        }

        public uint? ReadDword(uint offset)
        {
            var input = new byte[32 + 8];
            Encoding.ASCII.GetBytes("ioctl_read_dword").CopyTo(input, 0);
            BitConverter.GetBytes((long)offset).CopyTo(input, 32);
            var output = new byte[8];
            return DeviceIoControl(_h, Execute, input, input.Length, output, output.Length, out int n, IntPtr.Zero) && n == 8
                ? (uint)BitConverter.ToInt64(output, 0) : null;
        }

        public void Dispose() => _h.Dispose();
    }

    // ---------------------------------------------------------------- XMP / EXPO profiles
    static int U16(SPDAccessor s, int at) => s.At((ushort)at) | s.At((ushort)(at + 1)) << 8;

    void Add(SPDAccessor spd, string name, double volts, double tck, double taa, double trcd, double trp, double tras, double trfc)
    {
        if (tck <= 0.1 || tck > 2 || taa <= 0) return;
        _profiles.Add(new("MemoryProfile", name, $"/memory/dimm/{spd.Index}",
        [
            new("Voltage", "VDD", volts), new("Timing", "tCK", tck), new("Timing", "tAA", taa), new("Timing", "tRCD", trcd),
            new("Timing", "tRP", trp), new("Timing", "tRAS", tras), new("Timing", "tRFC", trfc),
        ]));
    }

    void Ddr5(SPDAccessor s)
    {
        // times: tCK, tAA, tRCD, tRP, tRAS in ps and tRFC1 in ns, little endian
        void Profile(string name, int vdd, int tck, int taa)
        {
            int code = s.At((ushort)vdd);
            Add(s, name, (code >> 5) + (code & 0x1F) * 0.05, U16(s, tck) / 1000.0, U16(s, taa) / 1000.0, U16(s, taa + 2) / 1000.0,
                U16(s, taa + 4) / 1000.0, U16(s, taa + 6) / 1000.0, U16(s, taa + 12));
        }
        bool expo = Encoding.ASCII.GetString([s.At(832), s.At(833), s.At(834), s.At(835)]) == "EXPO";
        if (expo)
        {
            int on = s.At(837);
            if ((on & 1) != 0) Profile("EXPO 1", 842, 846, 848);
            if ((on & 0x0E) != 0) Profile("EXPO 2", 882, 886, 888);
        }
        if (s.At(640) == 0x0C && s.At(641) == 0x4A)
        {
            int on = s.At(643);
            // EXPO is stored over the third XMP profile
            for (int i = 0; i < (expo ? 2 : 3); i++)
                if ((on >> i & 1) != 0) Profile($"XMP {i + 1}", 704 + i * 64 + 1, 704 + i * 64 + 5, 704 + i * 64 + 13);
        }
    }

    /// DDR5 modules make their own voltage, so the board can't measure it. The PMIC answers at
    /// the module's address - 8; register 0x21 is the VDD it is set to. Only reads: choosing
    /// what its ADC measures would be a write, so the ADC is used just when it already shows VDD.
    void Pmic(SMBusInterface bus, byte spdAddress, int index)
    {
        byte at = (byte)(spdAddress - 8);
        int set = bus.i2c_smbus_read_byte_data(at, 0x21);
        if (set is <= 0 or >= 0xFF) return;
        // JEDEC: 7 bits, 5 mV steps from 0.8 V. Overclocking PMICs have a mode that uses all 8.
        double jedec = 0.8 + (set >> 1) * 0.005, high = 0.8 + set * 0.005;
        List<Reading> s = [new("Voltage", "VDD", jedec), new("Voltage", "VDD high", high)];
        int adc = bus.i2c_smbus_read_byte_data(at, 0x30), raw = bus.i2c_smbus_read_byte_data(at, 0x31);
        if (adc >= 0 && (adc & 0x80) != 0 && (adc >> 3 & 0xF) == 0 && raw is > 0 and < 0xFF)
        {
            double measured = raw * 0.015;
            if (Math.Abs(measured - jedec) < 0.05) s.RemoveAt(1);
            else if (Math.Abs(measured - high) < 0.05) s.RemoveAt(0);
        }
        _profiles.Add(new("MemoryPmic", "PMIC", $"/memory/dimm/{index}", s));
    }

    void Ddr4(SPDAccessor s)
    {
        if (s.At(384) != 0x0C || s.At(385) != 0x4A) return;
        int on = s.At(386);
        for (int i = 0; i < 2; i++)
        {
            if ((on >> i & 1) == 0) continue;
            int o = 393 + i * 47;
            byte B(int at) => s.At((ushort)(o + at));
            // 125 ps units plus a signed correction in ps
            double T(int at, int fine) => (B(at) * 125 + (sbyte)B(fine)) / 1000.0;
            int vdd = B(0);
            Add(s, $"XMP {i + 1}", (vdd >> 7) + (vdd & 0x7F) / 100.0, T(3, 38), T(8, 37), T(9, 36), T(10, 35),
                ((B(11) & 0x0F) << 8 | B(12)) * 0.125, (B(14) | B(15) << 8) * 0.125);
        }
    }
}
