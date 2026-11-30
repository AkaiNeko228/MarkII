package com.akaineko.markii

import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.BatteryManager
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.FileOutputStream

/**
 * Benchmark of this phone / headset: CPU on one core and on all of them, memory
 * copy and storage write speed. The CPU work unit is the same as the PC's
 * (`crates/markii-core/src/bench.rs`), so the points can be compared.
 *
 * It runs only while the Benchmark tab is on screen: leaving the tab or the app
 * stops it, and the storage test's file is always deleted.
 */
object Bench {
    const val CPU_SECS = 5.0
    /** Same as the PC: a score is units per second ÷ this. */
    const val UNITS_PER_POINT = 50.0
    private const val FILE = "markii-benchmark.tmp"
    private const val KEEP = 20

    class Result(
        var date: String = "",
        var cpu: String = "",
        var threads: Int = 0,
        var cpuSingle: Double = 0.0,
        var cpuMulti: Double = 0.0,
        var memGbs: Double = 0.0,
        var diskWrite: Double = 0.0,
        /** Hottest battery temperature seen while it ran (°C). */
        var maxTemp: Double? = null,
        var maxMhz: Long? = null,
    ) {
        fun json() = JSONObject().apply {
            put("date", date); put("cpu", cpu); put("threads", threads)
            put("cpu_single", cpuSingle); put("cpu_multi", cpuMulti); put("mem_gbs", memGbs); put("disk_write", diskWrite)
            maxTemp?.let { put("max_temp", it) }
            maxMhz?.let { put("max_mhz", it) }
        }

        companion object {
            fun from(o: JSONObject) = Result(
                o.optString("date"), o.optString("cpu"), o.optInt("threads"),
                o.optDouble("cpu_single", 0.0), o.optDouble("cpu_multi", 0.0), o.optDouble("mem_gbs", 0.0), o.optDouble("disk_write", 0.0),
                if (o.has("max_temp")) o.optDouble("max_temp") else null,
                if (o.has("max_mhz")) o.optLong("max_mhz") else null,
            )
        }
    }

    /** 0 CPU 1 núcleo, 1 CPU todos, 2 memória, 3 armazenamento. */
    val steps = listOf("CPU · 1 núcleo", "CPU · todos os núcleos", "Memória · cópia", "Armazenamento · escrita")

    @Volatile var running = false; private set
    @Volatile var step = -1; private set
    @Volatile var frac = 0f; private set
    @Volatile var current: Result? = null; private set
    @Volatile var error: String? = null; private set
    @Volatile private var stopFlag = false
    @Volatile private var sink = 0L
    private var worker: Thread? = null

    /**
     * One CPU work unit: integer mixing and a small Mandelbrot grid. Must stay
     * equal to `unit()` in bench.rs: unit(0) = 16031745875932852815 and
     * unit(12345) = 15866235487391439900 (as unsigned numbers).
     */
    fun unit(seed: Long): Long {
        var x = seed or 1L
        var acc = 0L
        for (k in 0 until 2048) {
            x = x xor (x shl 13)
            x = x xor (x ushr 7)
            x = x xor (x shl 17)
            acc += x * 0x2545F4914F6CDD1DL
        }
        var n = 0L
        val off = (seed and 7L).toDouble() * 1e-3
        for (py in 0 until 16) {
            for (px in 0 until 16) {
                val cr = -2.0 + px * (2.5 / 16.0) + off
                val ci = -1.25 + py * (2.5 / 16.0)
                var zr = 0.0
                var zi = 0.0
                var i = 0L
                while (i < 64 && zr * zr + zi * zi <= 4.0) {
                    val t = zr * zr - zi * zi + cr
                    zi = 2.0 * zr * zi + ci
                    zr = t
                    i++
                }
                n += i
            }
        }
        return acc xor n
    }

    /** True when this phone computes the same numbers as the PC. */
    fun unitMatchesPc() =
        unit(0).toULong().toString() == "16031745875932852815" && unit(12345).toULong().toString() == "15866235487391439900"

    @Synchronized
    fun start(ctx: Context, onChange: () -> Unit) {
        if (running) return
        val app = ctx.applicationContext
        stopFlag = false
        running = true
        error = null
        step = 0
        frac = 0f
        current = Result(
            date = java.text.SimpleDateFormat("yyyy-MM-dd HH:mm", java.util.Locale.US).format(java.util.Date()),
            cpu = DeviceInfo.name() + (
                if (android.os.Build.VERSION.SDK_INT >= 31 && android.os.Build.SOC_MODEL.isNotBlank() && android.os.Build.SOC_MODEL != "unknown")
                    " · ${android.os.Build.SOC_MODEL}" else ""
            ),
            threads = Runtime.getRuntime().availableProcessors(),
        )
        File(app.cacheDir, FILE).delete()
        worker = Thread {
            try {
                if (!unitMatchesPc()) throw IllegalStateException("o teste de CPU deu um resultado diferente do PC")
                val r = current!!
                r.cpuSingle = cpu(0, 1, app, onChange)
                r.cpuMulti = cpu(1, r.threads, app, onChange)
                r.memGbs = memory(app, onChange)
                r.diskWrite = storage(app, onChange)
                save(app, r)
            } catch (e: InterruptedException) {
                error = "parado"
            } catch (e: Throwable) {
                error = if (stopFlag) "parado" else (e.message ?: e.toString())
            } finally {
                File(app.cacheDir, FILE).delete()
                running = false
                step = -1
                onChange()
            }
        }.apply { name = "markii-bench"; priority = Thread.NORM_PRIORITY; start() }
    }

    /** Ends a run; the storage file is removed by the worker before it exits. */
    fun stop() {
        stopFlag = true
    }

    private fun check() {
        if (stopFlag) throw InterruptedException()
    }

    private fun sense(ctx: Context) {
        val r = current ?: return
        val b = ctx.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
        val t = b?.getIntExtra(BatteryManager.EXTRA_TEMPERATURE, Int.MIN_VALUE) ?: Int.MIN_VALUE
        if (t != Int.MIN_VALUE && t > 0) r.maxTemp = maxOf(r.maxTemp ?: 0.0, t / 10.0)
        // fastest core right now (some phones hide it: then nothing is shown)
        var mhz = 0L
        for (i in 0 until r.threads) {
            try {
                mhz = maxOf(mhz, File("/sys/devices/system/cpu/cpu$i/cpufreq/scaling_cur_freq").readText().trim().toLong() / 1000)
            } catch (_: Exception) {}
        }
        if (mhz > 0) r.maxMhz = maxOf(r.maxMhz ?: 0L, mhz)
    }

    private fun cpu(s: Int, threads: Int, ctx: Context, onChange: () -> Unit): Double {
        step = s
        frac = 0f
        onChange()
        val t0 = System.nanoTime()
        val end = t0 + (CPU_SECS * 1e9).toLong()
        val counts = LongArray(threads)
        val ts = (0 until threads).map { i ->
            Thread {
                var n = 0L
                var acc = 0L
                while (System.nanoTime() < end && !stopFlag) {
                    for (k in 0 until 8) {
                        acc = acc xor unit(n + i * 7919L)
                        n++
                    }
                }
                counts[i] = n
                sink = sink xor acc // used, so the work can't be skipped
            }.apply { start() }
        }
        while (ts.any { it.isAlive }) {
            frac = ((System.nanoTime() - t0) / (CPU_SECS * 1e9)).toFloat().coerceIn(0f, 1f)
            sense(ctx)
            onChange()
            Thread.sleep(250)
        }
        check()
        return counts.sum() / ((System.nanoTime() - t0) / 1e9) / UNITS_PER_POINT
    }

    /** Copies a buffer with every core for ~2 s: GB copied per second. */
    private fun memory(ctx: Context, onChange: () -> Unit): Double {
        step = 2
        frac = 0f
        onChange()
        val bytes = minOf(64L shl 20, Runtime.getRuntime().maxMemory() / 6).coerceAtLeast(8L shl 20)
        val n = (bytes / 8).toInt()
        val src = LongArray(n) { it.toLong() }
        val dst = LongArray(n)
        val threads = Runtime.getRuntime().availableProcessors()
        val chunk = (n + threads - 1) / threads
        fun copy() {
            val ts = (0 until threads).mapNotNull { k ->
                val a = k * chunk
                val len = minOf(chunk, n - a)
                if (len <= 0) null else Thread { System.arraycopy(src, a, dst, a, len) }.apply { start() }
            }
            ts.forEach { it.join() }
        }
        copy()
        val t0 = System.nanoTime()
        var copied = 0L
        while (System.nanoTime() - t0 < 2_000_000_000L) {
            check()
            copy()
            copied += bytes
            frac = ((System.nanoTime() - t0) / 2e9).toFloat()
            onChange()
        }
        return copied / ((System.nanoTime() - t0) / 1e9) / 1e9
    }

    /** Writes up to 256 MB in 4 MB blocks and flushes it to storage: MB/s. */
    private fun storage(ctx: Context, onChange: () -> Unit): Double {
        step = 3
        frac = 0f
        onChange()
        val dir = ctx.cacheDir
        val block = 4 shl 20
        val size = minOf(256L shl 20, dir.usableSpace / 4) / block * block
        if (size < (32L shl 20)) throw IllegalStateException("pouco espaço livre para o teste")
        val buf = ByteArray(block)
        java.util.Random(7).nextBytes(buf) // random data: storage that compresses can't cheat
        val f = File(dir, FILE)
        val t0 = System.nanoTime()
        FileOutputStream(f).use { out ->
            val blocks = (size / block).toInt()
            for (i in 0 until blocks) {
                check()
                out.write(buf)
                frac = i.toFloat() / blocks
                if (i % 4 == 0) onChange()
            }
            out.fd.sync()
        }
        val mbs = size / ((System.nanoTime() - t0) / 1e9) / 1e6
        f.delete()
        return mbs
    }

    // ---- history (newest first)
    fun history(ctx: Context): List<Result> {
        val s = ctx.getSharedPreferences("markii", Context.MODE_PRIVATE).getString("bench_history", null) ?: return emptyList()
        return try {
            val a = JSONArray(s)
            (0 until a.length()).map { Result.from(a.getJSONObject(it)) }
        } catch (_: Exception) {
            emptyList()
        }
    }

    private fun save(ctx: Context, r: Result) {
        val h = listOf(r) + history(ctx).take(KEEP - 1)
        val a = JSONArray()
        h.forEach { a.put(it.json()) }
        ctx.getSharedPreferences("markii", Context.MODE_PRIVATE).edit().putString("bench_history", a.toString()).apply()
    }

    fun clearHistory(ctx: Context) {
        ctx.getSharedPreferences("markii", Context.MODE_PRIVATE).edit().remove("bench_history").apply()
    }
}
