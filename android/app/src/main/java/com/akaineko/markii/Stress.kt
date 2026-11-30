package com.akaineko.markii

import android.app.ActivityManager
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.Uri
import android.os.BatteryManager
import android.os.Build
import android.os.PowerManager
import java.io.File
import java.io.FileOutputStream

/**
 * Stress test of this phone / headset: loads the CPU, the GPU, the memory and/or
 * the storage, one after another or together, and records every reading it can
 * get each second (battery temperature, voltage, current and power, thermal
 * sensors, clock of each core, thermal status, memory) to a CSV.
 *
 * Like the benchmark, it only runs with the tab on screen: leaving it stops the
 * test. It also stops by itself when the device gets too hot.
 */
object Stress {
    const val REST_SECS = 20
    /** Stops here: the battery is the part that suffers first on a phone. */
    const val BATTERY_LIMIT = 46.0
    /** PowerManager.THERMAL_STATUS_SEVERE: the system is already throttling hard. */
    const val THERMAL_LIMIT = 3

    val targets = listOf("CPU", "GPU", "Memória", "Armazenamento")

    class Phase(val name: String, val targets: List<Int>, val secs: Int)

    class Stat {
        var min = 0.0; var max = 0.0; var sum = 0.0; var n = 0
        fun add(v: Double) {
            if (n == 0) { min = v; max = v } else { min = minOf(min, v); max = maxOf(max, v) }
            sum += v; n++
        }
        val avg get() = if (n == 0) 0.0 else sum / n
    }

    fun plan(chosen: List<Int>, together: Boolean, secs: Int): List<Phase> {
        val v = mutableListOf(Phase("Repouso (antes)", emptyList(), REST_SECS))
        if (together) {
            v += Phase(chosen.joinToString(" + ") { targets[it] }, chosen, secs)
            v += Phase("Repouso (depois)", emptyList(), REST_SECS)
        } else {
            chosen.forEach {
                v += Phase(targets[it], listOf(it), secs)
                v += Phase("Repouso (depois: ${targets[it]})", emptyList(), REST_SECS)
            }
        }
        return v
    }

    @Volatile var running = false; private set
    @Volatile var phases: List<Phase> = emptyList(); private set
    @Volatile var phase = 0; private set
    @Volatile var phaseSecs = 0.0; private set
    @Volatile var ended: String? = null; private set
    @Volatile var memErrors = 0L; private set
    @Volatile var memMb = 0L; private set
    @Volatile var gpuName = ""; private set
    @Volatile var gpuError: String? = null; private set
    @Volatile var storageMbs = 0.0; private set
    @Volatile var storageError: String? = null; private set
    /** Where the CSV went (a path or "Downloads/Mark II/..."), and a Uri to share it (Android 10+). */
    @Volatile var saved: String? = null; private set
    @Volatile var savedUri: Uri? = null; private set
    @Volatile var live: List<Pair<String, Double>> = emptyList(); private set
    /** Per phase: reading → stats. */
    @Volatile var stats: List<LinkedHashMap<String, Stat>> = emptyList(); private set

    @Volatile private var stopFlag = false
    @Volatile private var sink = 0L
    private var t0 = 0L
    private val columns = mutableListOf<String>()
    private val rows = mutableListOf<Triple<Double, Int, Map<String, Double>>>()

    @Synchronized
    fun start(ctx: Context, plan: List<Phase>, onChange: () -> Unit) {
        if (running || plan.isEmpty()) return
        val app = ctx.applicationContext
        stopFlag = false
        running = true
        phases = plan
        phase = 0
        phaseSecs = 0.0
        ended = null
        memErrors = 0; memMb = 0
        gpuName = ""; gpuError = null
        storageMbs = 0.0; storageError = null
        saved = null; savedUri = null
        live = emptyList()
        stats = plan.map { LinkedHashMap<String, Stat>() }
        synchronized(rows) { rows.clear(); columns.clear() }
        t0 = System.nanoTime()
        File(app.cacheDir, FILE).delete()
        Thread {
            try {
                // readings every second, in their own thread
                val sampler = Thread {
                    while (running && !stopFlag) {
                        sample(app)
                        onChange()
                        try { Thread.sleep(1000) } catch (_: InterruptedException) { break }
                    }
                }.apply { name = "markii-stress-sensors"; start() }
                for ((i, ph) in plan.withIndex()) {
                    if (stopFlag) break
                    phase = i
                    phaseSecs = 0.0
                    val stop = java.util.concurrent.atomic.AtomicBoolean(false)
                    val loads = ph.targets.flatMap { load(it, app, stop) }
                    val start = System.nanoTime()
                    while (!stopFlag && (System.nanoTime() - start) / 1e9 < ph.secs) {
                        Thread.sleep(200)
                        phaseSecs = (System.nanoTime() - start) / 1e9
                        onChange()
                    }
                    stop.set(true)
                    loads.forEach { it.join(5000) }
                }
                sampler.interrupt()
                sampler.join(2000)
            } catch (e: Throwable) {
                if (ended == null) ended = e.message ?: e.toString()
            } finally {
                File(app.cacheDir, FILE).delete()
                try { save(app) } catch (e: Throwable) { saved = "não foi possível salvar: ${e.message}" }
                running = false
                onChange()
            }
        }.apply { name = "markii-stress"; start() }
    }

    fun stop(why: String = "parado por você") {
        if (running && ended == null) ended = why
        stopFlag = true
    }

    // ------------------------------------------------------------------ loads
    private fun load(target: Int, ctx: Context, stop: java.util.concurrent.atomic.AtomicBoolean): List<Thread> = when (target) {
        0 -> (0 until Runtime.getRuntime().availableProcessors()).map { i -> Thread { cpuLoad(i.toLong(), stop) }.apply { start() } }
        1 -> listOf(Thread {
            try { GpuLoad.run(stop) { gpuName = it } } catch (e: Throwable) { gpuError = e.message ?: e.toString() }
        }.apply { start() })
        2 -> memLoad(stop)
        else -> listOf(Thread {
            try { storageLoad(ctx, stop) } catch (e: Throwable) { if (!stop.get()) storageError = e.message ?: e.toString() }
        }.apply { start() })
    }

    private fun cpuLoad(seed: Long, stop: java.util.concurrent.atomic.AtomicBoolean) {
        val a = DoubleArray(64) { 1.0001 }
        var acc = 0L
        var n = seed
        while (!stop.get() && !stopFlag) {
            for (k in 0 until 4) { acc = acc xor Bench.unit(n); n++ }
            for (r in 0 until 5000) for (j in 0 until 64) a[j] = a[j] * 0.9999 + 1e-9
        }
        sink = sink xor acc xor a[7].toRawBits()
    }

    /** Fills as much memory as the app may use and checks it, over and over. */
    private fun memLoad(stop: java.util.concurrent.atomic.AtomicBoolean): List<Thread> {
        val budget = (Runtime.getRuntime().maxMemory() * 0.6).toLong()
        val chunk = 1 shl 20 // longs (8 MB)
        val blocks = mutableListOf<LongArray>()
        try {
            while ((blocks.size + 1L) * chunk * 8 <= budget) blocks += LongArray(chunk)
        } catch (_: OutOfMemoryError) {
            if (blocks.isNotEmpty()) blocks.removeAt(blocks.size - 1)
        }
        memMb = blocks.size * 8L
        val threads = maxOf(2, minOf(4, Runtime.getRuntime().availableProcessors() / 2))
        return (0 until threads).map { t ->
            Thread {
                val mine = blocks.filterIndexed { i, _ -> i % threads == t }
                var pass = t * -0x61c8864680b583ebL
                while (!stop.get() && !stopFlag) {
                    pass += -0x2e4ab5cd2e6d12fdL
                    mine.forEachIndexed { bi, b -> val k = pass xor (bi.toLong() shl 32); for (i in b.indices) b[i] = k xor (i * 0x2545F4914F6CDD1DL) }
                    var bad = 0L
                    mine.forEachIndexed { bi, b -> val k = pass xor (bi.toLong() shl 32); for (i in b.indices) if (b[i] != k xor (i * 0x2545F4914F6CDD1DL)) bad++ }
                    if (bad > 0) synchronized(this) { memErrors += bad }
                }
            }.apply { start() }
        }
    }

    private const val FILE = "markii-stress.tmp"

    private fun storageLoad(ctx: Context, stop: java.util.concurrent.atomic.AtomicBoolean) {
        val block = 4 shl 20
        val size = minOf(256L shl 20, ctx.cacheDir.usableSpace / 4) / block * block
        if (size < (32L shl 20)) throw IllegalStateException("pouco espaço livre no armazenamento")
        val buf = ByteArray(block).also { java.util.Random(3).nextBytes(it) }
        val f = File(ctx.cacheDir, FILE)
        val start = System.nanoTime()
        var moved = 0L
        try {
            while (!stop.get() && !stopFlag) {
                FileOutputStream(f).use { out ->
                    for (i in 0 until (size / block).toInt()) {
                        if (stop.get() || stopFlag) return
                        out.write(buf)
                        moved += block
                        storageMbs = moved / ((System.nanoTime() - start) / 1e9) / 1e6
                    }
                    out.fd.sync()
                }
                f.inputStream().use { inp ->
                    while (true) {
                        if (stop.get() || stopFlag) return
                        val n = inp.read(buf)
                        if (n <= 0) break
                        moved += n
                        storageMbs = moved / ((System.nanoTime() - start) / 1e9) / 1e6
                    }
                }
            }
        } finally {
            f.delete()
        }
    }

    // --------------------------------------------------------------- readings
    private fun read(path: String) = try { File(path).readText().trim() } catch (_: Exception) { null }

    /** Every reading the system lets an app have, with its name and unit. */
    fun readings(ctx: Context): List<Pair<String, Double>> {
        val v = mutableListOf<Pair<String, Double>>()
        fun put(k: String, x: Double?) { if (x != null && x.isFinite()) v += k to x }
        val b = ctx.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
        if (b != null) {
            val level = b.getIntExtra(BatteryManager.EXTRA_LEVEL, -1)
            val scale = b.getIntExtra(BatteryManager.EXTRA_SCALE, 100)
            if (level >= 0 && scale > 0) put("Bateria carga (%)", level * 100.0 / scale)
            val t = b.getIntExtra(BatteryManager.EXTRA_TEMPERATURE, Int.MIN_VALUE)
            if (t != Int.MIN_VALUE && t > 0) put("Bateria temperatura (°C)", t / 10.0)
            val mv = b.getIntExtra(BatteryManager.EXTRA_VOLTAGE, -1)
            val volts = if (mv > 0) (if (mv > 100) mv / 1000.0 else mv.toDouble()) else null
            put("Bateria tensão (V)", volts)
            val st = b.getIntExtra(BatteryManager.EXTRA_STATUS, -1)
            put("Carregando (1 sim / 0 não)", if (st == BatteryManager.BATTERY_STATUS_CHARGING || st == BatteryManager.BATTERY_STATUS_FULL) 1.0 else 0.0)
            if (Build.VERSION.SDK_INT >= 21) {
                val bm = ctx.getSystemService(Context.BATTERY_SERVICE) as BatteryManager
                val ua = bm.getIntProperty(BatteryManager.BATTERY_PROPERTY_CURRENT_NOW)
                if (ua != Int.MIN_VALUE && ua != 0) {
                    // some phones report mA instead of µA
                    val amps = if (kotlin.math.abs(ua) > 20_000) ua / 1e6 else ua / 1e3
                    put("Bateria corrente (A)", amps)
                    if (volts != null) put("Consumo da bateria (W)", kotlin.math.abs(amps) * volts)
                }
            }
        }
        if (Build.VERSION.SDK_INT >= 29) {
            val pm = ctx.getSystemService(Context.POWER_SERVICE) as PowerManager
            put("Estado térmico (0 normal … 6 desligando)", pm.currentThermalStatus.toDouble())
            if (Build.VERSION.SDK_INT >= 30) {
                val h = pm.getThermalHeadroom(0).toDouble()
                if (!h.isNaN()) put("Folga térmica (1 = no limite)", h)
            }
        }
        // thermal sensors the system lets apps read
        File("/sys/class/thermal").listFiles { f -> f.name.startsWith("thermal_zone") }
            ?.sortedBy { it.name.removePrefix("thermal_zone").toIntOrNull() ?: 0 }
            ?.take(60)
            ?.forEach { z ->
                val type = read("${z.path}/type") ?: return@forEach
                val raw = read("${z.path}/temp")?.toDoubleOrNull() ?: return@forEach
                val c = if (kotlin.math.abs(raw) > 1000) raw / 1000 else raw
                if (c in 1.0..150.0) put("Sensor $type (°C)", c)
            }
        // clock of each core
        for (i in 0 until Runtime.getRuntime().availableProcessors()) {
            read("/sys/devices/system/cpu/cpu$i/cpufreq/scaling_cur_freq")?.toLongOrNull()?.let { put("CPU núcleo $i clock (MHz)", it / 1000.0) }
        }
        // Adreno GPU (Snapdragon, Quest): load and clock, when readable
        read("/sys/class/kgsl/kgsl-3d0/gpu_busy_percentage")?.removeSuffix("%")?.trim()?.toDoubleOrNull()?.let { put("GPU uso (%)", it) }
        read("/sys/class/kgsl/kgsl-3d0/devfreq/cur_freq")?.toLongOrNull()?.let { put("GPU clock (MHz)", it / 1e6) }
        read("/sys/class/kgsl/kgsl-3d0/temp")?.toDoubleOrNull()?.let { put("GPU temperatura (°C)", if (it > 1000) it / 1000 else it) }
        // memory
        val mi = ActivityManager.MemoryInfo()
        (ctx.getSystemService(Context.ACTIVITY_SERVICE) as ActivityManager).getMemoryInfo(mi)
        if (mi.totalMem > 0) {
            put("RAM usada (GB)", (mi.totalMem - mi.availMem) / 1e9)
            put("RAM uso (%)", (mi.totalMem - mi.availMem) * 100.0 / mi.totalMem)
        }
        if (storageMbs > 0) put("Armazenamento (MB/s)", storageMbs)
        return v.distinctBy { it.first }
    }

    private fun sample(ctx: Context) {
        val r = readings(ctx)
        live = r
        val p = phase
        stats.getOrNull(p)?.let { m -> r.forEach { (k, x) -> m.getOrPut(k) { Stat() }.add(x) } }
        synchronized(rows) {
            r.forEach { (k, _) -> if (k !in columns) columns += k }
            rows += Triple((System.nanoTime() - t0) / 1e9, p, r.toMap())
        }
        // too hot: stop before the device has to protect itself
        if (phases.getOrNull(p)?.targets?.isNotEmpty() == true) {
            r.firstOrNull { it.first == "Bateria temperatura (°C)" }?.second?.let {
                if (it >= BATTERY_LIMIT) stop("a bateria chegou a %.0f °C (limite %.0f °C)".format(it, BATTERY_LIMIT))
            }
            r.firstOrNull { it.first.startsWith("Estado térmico") }?.second?.let {
                if (it >= THERMAL_LIMIT) stop("o sistema avisou aquecimento sério (estado térmico ${it.toInt()})")
            }
        }
    }

    // ------------------------------------------------------------------- files
    private fun num(v: Double) = "%.3f".format(java.util.Locale.US, v).trimEnd('0').trimEnd('.').replace('.', ',')

    /** CSV (every reading) and a summary, in Downloads/Mark II (Android 10+) or the app's folder. */
    private fun save(ctx: Context) {
        val stamp = java.text.SimpleDateFormat("yyyy-MM-dd-HH-mm", java.util.Locale.US).format(java.util.Date())
        val csv = StringBuilder("﻿tempo (s);fase")
        val txt = StringBuilder("﻿Mark II · teste de stress · ${DeviceInfo.name()} · $stamp\n")
        synchronized(rows) {
            if (rows.isEmpty()) return
            columns.forEach { csv.append(';').append(it) }
            csv.append('\n')
            rows.forEach { (t, p, m) ->
                csv.append(num(t)).append(';').append(phases.getOrNull(p)?.name ?: "")
                columns.forEach { c -> csv.append(';'); m[c]?.let { csv.append(num(it)) } }
                csv.append('\n')
            }
        }
        ended?.let { txt.append("Terminou antes: $it\n") }
        if (memMb > 0) txt.append("Memória testada: $memMb MB · erros encontrados: $memErrors\n")
        if (gpuName.isNotEmpty()) txt.append("GPU: $gpuName\n")
        phases.forEachIndexed { i, ph ->
            val m = stats.getOrNull(i) ?: return@forEachIndexed
            if (m.isEmpty()) return@forEachIndexed
            txt.append("\n== ${ph.name} ==\n")
            m.forEach { (k, s) -> txt.append("$k: mín ${num(s.min)} · média ${num(s.avg)} · máx ${num(s.max)}\n") }
        }
        val name = "stress-$stamp"
        if (Build.VERSION.SDK_INT >= 29) {
            val r = ctx.contentResolver
            fun put(file: String, mime: String, body: String): Uri? {
                val cv = ContentValues().apply {
                    put(android.provider.MediaStore.MediaColumns.DISPLAY_NAME, file)
                    put(android.provider.MediaStore.MediaColumns.MIME_TYPE, mime)
                    put(android.provider.MediaStore.MediaColumns.RELATIVE_PATH, "Download/Mark II")
                }
                val uri = r.insert(android.provider.MediaStore.Downloads.EXTERNAL_CONTENT_URI, cv) ?: return null
                r.openOutputStream(uri)?.use { it.write(body.toByteArray()) }
                return uri
            }
            savedUri = put("$name.csv", "text/csv", csv.toString())
            put("$name-resumo.txt", "text/plain", txt.toString())
            saved = "Downloads/Mark II/$name.csv"
        } else {
            val dir = File(ctx.getExternalFilesDir(null) ?: ctx.filesDir, "stress").apply { mkdirs() }
            File(dir, "$name.csv").writeText(csv.toString())
            File(dir, "$name-resumo.txt").writeText(txt.toString())
            saved = File(dir, "$name.csv").path
        }
    }
}
