// Real memory timings. LibreHardwareMonitor only reports the JEDEC minimum times of the
// SPD, which are not what a kit with XMP/EXPO runs at. This adds, read-only:
//   "MemoryController"  timings in use, in clocks (AMD Zen memory controller registers)
//   "MemoryProfile"     the XMP / EXPO profiles stored in each module (ns and volts)
using System.Text;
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
        if (!pc.Hardware.Any(h => h.HardwareType == HardwareType.Cpu && h.Identifier.ToString().StartsWith("/amdcpu"))) return;
        try { ReadZen(); } catch { }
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
                    if (spd is DDR5Accessor) Ddr5(spd);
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
