// Frames per second of each program, for the overlay. Nothing is injected into the games:
// Windows itself reports every frame a program presents (ETW), and this only counts them.
// D3D10/11/12 come from DXGI, D3D9 from its own provider; programs that use neither
// (Vulkan, OpenGL) are counted from the graphics kernel.
using System.Runtime.InteropServices;

record FpsReading(uint Pid, double Fps, double Low, double Ms);

sealed class FpsMeter : IDisposable
{
    const string Session = "MarkII-FPS";
    const int PropsSize = 120, NameBytes = 256;
    static readonly Guid Dxgi = new("CA11C036-0102-4A2D-A6AD-F03CFED5D3C9");
    static readonly Guid D3d9 = new("783ACA0A-790E-4D7F-8451-AA850511C6B9");
    static readonly Guid DxgKrnl = new("802EC45A-1E99-4B83-9920-87C98277BA9D");

    // One swap chain of one program: the times (100 ns) of its last frames.
    sealed class Chain
    {
        public readonly Queue<long> Times = new();
        public long Last;
    }

    readonly Dictionary<(uint Pid, ulong Chain, bool Kernel), Chain> _chains = [];
    readonly Callback _callback; // kept alive while the trace runs
    ulong _session, _trace;
    Thread? _thread;

    FpsMeter() => _callback = OnEvent;

    /// Null without the right to trace (no administrator).
    public static FpsMeter? Start()
    {
        var m = new FpsMeter();
        if (m.Open()) return m;
        m.Dispose();
        return null;
    }

    bool Open()
    {
        StopSession(); // left over if an older helper was killed
        var props = Props();
        try
        {
            if (StartTraceW(out _session, Session, props) != 0) { _session = 0; return false; }
        }
        finally { Marshal.FreeHGlobal(props); }
        bool any = Enable(Dxgi, 4, 0, [42, 55]);
        any |= Enable(D3d9, 4, 0, [1]);
        any |= Enable(DxgKrnl, 4, 0x8000000, [184]);
        if (!any) return false;

        // EVENT_TRACE_LOGFILEW (x64)
        var log = Marshal.AllocHGlobal(448);
        var name = Marshal.StringToHGlobalUni(Session);
        try
        {
            Zero(log, 448);
            Marshal.WriteIntPtr(log, 8, name);
            Marshal.WriteInt32(log, 28, 0x100 | 0x10000000); // real time, event records
            Marshal.WriteIntPtr(log, 424, Marshal.GetFunctionPointerForDelegate(_callback));
            _trace = OpenTraceW(log);
        }
        finally { Marshal.FreeHGlobal(log); Marshal.FreeHGlobal(name); }
        if (_trace == ulong.MaxValue) { _trace = 0; return false; }
        _thread = new Thread(() => { var h = _trace; ProcessTrace(ref h, 1, IntPtr.Zero, IntPtr.Zero); }) { IsBackground = true };
        _thread.Start();
        return true;
    }

    /// Asks only for the events that mean "a frame was presented".
    bool Enable(Guid provider, byte level, ulong keyword, ushort[] ids)
    {
        var filter = Marshal.AllocHGlobal(4 + ids.Length * 2);
        var desc = Marshal.AllocHGlobal(16);
        var par = Marshal.AllocHGlobal(48);
        try
        {
            Marshal.WriteByte(filter, 0, 1); // only these ids
            Marshal.WriteByte(filter, 1, 0);
            Marshal.WriteInt16(filter, 2, (short)ids.Length);
            for (int i = 0; i < ids.Length; i++) Marshal.WriteInt16(filter, 4 + i * 2, (short)ids[i]);
            Marshal.WriteInt64(desc, 0, filter.ToInt64());
            Marshal.WriteInt32(desc, 8, 4 + ids.Length * 2);
            Marshal.WriteInt32(desc, 12, unchecked((int)0x80000200)); // EVENT_FILTER_TYPE_EVENT_ID
            Zero(par, 48);
            Marshal.WriteInt32(par, 0, 2); // ENABLE_TRACE_PARAMETERS_VERSION_2
            Marshal.WriteIntPtr(par, 32, desc);
            Marshal.WriteInt32(par, 40, 1);
            return EnableTraceEx2(_session, ref provider, 1, level, keyword, 0, 0, par) == 0;
        }
        finally { Marshal.FreeHGlobal(par); Marshal.FreeHGlobal(desc); Marshal.FreeHGlobal(filter); }
    }

    void OnEvent(IntPtr rec)
    {
        try
        {
            uint pid = (uint)Marshal.ReadInt32(rec, 12);
            long time = Marshal.ReadInt64(rec, 16);
            int provider = Marshal.ReadInt32(rec, 24);
            int id = (ushort)Marshal.ReadInt16(rec, 40);
            bool dxgi = provider == 0xCA11C036u.ToInt(), d3d9 = provider == 0x783ACA0Au.ToInt(), kernel = provider == 0x802EC45Au.ToInt();
            if (!(dxgi && id is (42 or 55)) && !(d3d9 && id == 1) && !(kernel && id == 184)) return;
            ulong chain = 0;
            if (!kernel)
            {
                // payload: the swap chain's address, then the Present flags
                int ptr = (Marshal.ReadInt16(rec, 4) & 0x20) != 0 ? 4 : 8;
                int len = (ushort)Marshal.ReadInt16(rec, 86);
                var data = Marshal.ReadIntPtr(rec, 96);
                if (len >= ptr) chain = ptr == 4 ? (uint)Marshal.ReadInt32(data) : (ulong)Marshal.ReadInt64(data);
                if (dxgi && len >= ptr + 4 && (Marshal.ReadInt32(data, ptr) & 1) != 0) return; // DXGI_PRESENT_TEST: no frame
            }
            lock (_chains)
            {
                if (!_chains.TryGetValue((pid, chain, kernel), out var c)) _chains[(pid, chain, kernel)] = c = new Chain();
                c.Times.Enqueue(time);
                c.Last = time;
                // the 1% low looks at the last 10 s
                while (c.Times.Count > 10000 || c.Times.Peek() < time - 100_000_000) c.Times.Dequeue();
            }
        }
        catch { }
    }

    /// The programs presenting right now. Each one counts its busiest swap chain.
    public List<FpsReading> Read()
    {
        long now = DateTime.UtcNow.ToFileTimeUtc();
        var found = new List<(bool Kernel, FpsReading R)>();
        lock (_chains)
        {
            foreach (var key in _chains.Where(c => c.Value.Last < now - 30_000_000).Select(c => c.Key).ToList()) _chains.Remove(key);
            foreach (var (key, c) in _chains)
                if (Stats(c.Times.ToArray()) is { } s) found.Add((key.Kernel, new(key.Pid, s.Fps, s.Low, s.Ms)));
        }
        return found.GroupBy(f => f.R.Pid)
            .Select(g => g.OrderBy(f => f.Kernel).ThenByDescending(f => f.R.Fps).First().R)
            .OrderByDescending(r => r.Fps).Take(16).ToList();
    }

    /// FPS over the last second of frames, the 1% low of the last 10 s and the mean frame time.
    public static (double Fps, double Low, double Ms)? Stats(long[] t)
    {
        if (t.Length < 3) return null;
        long end = t[^1];
        int first = Array.FindIndex(t, x => x >= end - 10_000_000);
        if (t.Length - first < 3) first = t.Length - 3;
        double span = (end - t[first]) / 1e7;
        if (span <= 0) return null;
        double fps = (t.Length - 1 - first) / span;
        var gaps = new double[t.Length - 1];
        for (int i = 1; i < t.Length; i++) gaps[i - 1] = (t[i] - t[i - 1]) / 1e4;
        Array.Sort(gaps);
        double slow = gaps[Math.Min(gaps.Length - 1, (int)(gaps.Length * 0.99))];
        return (fps, slow > 0 ? Math.Min(1000 / slow, fps) : fps, 1000 / fps);
    }

    public void Dispose()
    {
        if (_trace != 0) CloseTrace(_trace);
        StopSession(); // a trace session outlives its process unless it is stopped
        _thread?.Join(2000);
        _session = _trace = 0;
    }

    static IntPtr Props()
    {
        var p = Marshal.AllocHGlobal(PropsSize + NameBytes);
        Zero(p, PropsSize + NameBytes);
        Marshal.WriteInt32(p, 0, PropsSize + NameBytes);
        Marshal.WriteInt32(p, 40, 1);        // clock: QPC
        Marshal.WriteInt32(p, 44, 0x20000);  // WNODE_FLAG_TRACED_GUID
        Marshal.WriteInt32(p, 48, 64);       // buffer, KB
        Marshal.WriteInt32(p, 64, 0x100);    // real time, no file
        Marshal.WriteInt32(p, 68, 1);        // flush every second
        Marshal.WriteInt32(p, 116, PropsSize); // where the session name goes
        return p;
    }

    static void StopSession()
    {
        var p = Props();
        try { ControlTraceW(0, Session, p, 1); } finally { Marshal.FreeHGlobal(p); }
    }

    static void Zero(IntPtr p, int n) { for (int i = 0; i < n; i++) Marshal.WriteByte(p, i, 0); }

    [UnmanagedFunctionPointer(CallingConvention.StdCall)]
    delegate void Callback(IntPtr record);
    [DllImport("advapi32.dll", CharSet = CharSet.Unicode)] static extern int StartTraceW(out ulong session, string name, IntPtr props);
    [DllImport("advapi32.dll", CharSet = CharSet.Unicode)] static extern int ControlTraceW(ulong session, string name, IntPtr props, uint code);
    [DllImport("advapi32.dll")] static extern int EnableTraceEx2(ulong session, ref Guid provider, uint code, byte level, ulong any, ulong all, uint timeout, IntPtr par);
    [DllImport("advapi32.dll")] static extern ulong OpenTraceW(IntPtr logfile);
    [DllImport("advapi32.dll")] static extern int ProcessTrace(ref ulong trace, uint count, IntPtr start, IntPtr end);
    [DllImport("advapi32.dll")] static extern int CloseTrace(ulong trace);
}

static class Bits
{
    public static int ToInt(this uint v) => unchecked((int)v);
}
