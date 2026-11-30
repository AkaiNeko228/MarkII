package com.akaineko.markii

import android.opengl.EGL14
import android.opengl.GLES20
import android.opengl.GLES30
import android.opengl.GLES31
import android.os.Build
import java.util.concurrent.atomic.AtomicBoolean

/**
 * GPU load for the stress test: an OpenGL ES 3.1 compute shader full of
 * multiply-adds, on an off-screen context (nothing is drawn on screen).
 * Same idea as the PC's (crates/markii-core/src/gpu_stress.rs).
 */
object GpuLoad {
    private const val SHADER = """#version 310 es
layout(local_size_x = 64) in;
layout(std430, binding = 0) buffer B { vec4 d[]; };
void main() {
    uint i = gl_GlobalInvocationID.x;
    vec4 a = d[i];
    vec4 b = vec4(0.9999, 1.0001, 0.99995, 1.00005);
    vec4 c = vec4(0.0001, -0.0001, 0.00005, -0.00005);
    for (int k = 0; k < 512; k++) {
        a = a * b + c;
        b = b * a - c;
    }
    d[i] = a + b;
}
"""
    /** vec4 elements (16 MB). */
    private const val N = 1 shl 20

    fun run(stop: AtomicBoolean, named: (String) -> Unit) {
        if (Build.VERSION.SDK_INT < 21) throw IllegalStateException("precisa do Android 5 ou mais novo")
        val dpy = EGL14.eglGetDisplay(EGL14.EGL_DEFAULT_DISPLAY)
        val ver = IntArray(2)
        if (!EGL14.eglInitialize(dpy, ver, 0, ver, 1)) throw IllegalStateException("EGL não iniciou")
        val cfgs = arrayOfNulls<android.opengl.EGLConfig>(1)
        val n = IntArray(1)
        val EGL_OPENGL_ES3_BIT = 0x40
        EGL14.eglChooseConfig(
            dpy, intArrayOf(EGL14.EGL_RENDERABLE_TYPE, EGL_OPENGL_ES3_BIT, EGL14.EGL_SURFACE_TYPE, EGL14.EGL_PBUFFER_BIT, EGL14.EGL_NONE), 0,
            cfgs, 0, 1, n, 0,
        )
        val cfg = cfgs[0]
        if (n[0] < 1 || cfg == null) {
            throw IllegalStateException("a GPU não tem OpenGL ES 3")
        }
        val ctx = EGL14.eglCreateContext(dpy, cfg, EGL14.EGL_NO_CONTEXT, intArrayOf(EGL14.EGL_CONTEXT_CLIENT_VERSION, 3, EGL14.EGL_NONE), 0)
        val surf = EGL14.eglCreatePbufferSurface(dpy, cfg, intArrayOf(EGL14.EGL_WIDTH, 1, EGL14.EGL_HEIGHT, 1, EGL14.EGL_NONE), 0)
        try {
            if (ctx == EGL14.EGL_NO_CONTEXT || !EGL14.eglMakeCurrent(dpy, surf, surf, ctx)) throw IllegalStateException("não foi possível usar a GPU")
            val version = GLES20.glGetString(GLES20.GL_VERSION) ?: ""
            named(listOfNotNull(GLES20.glGetString(GLES20.GL_RENDERER), version).joinToString(" · "))
            val major = Regex("""OpenGL ES (\d+)\.(\d+)""").find(version)?.groupValues?.drop(1)?.map { it.toInt() } ?: listOf(0, 0)
            if (major[0] < 3 || (major[0] == 3 && major[1] < 1)) throw IllegalStateException("a GPU não tem OpenGL ES 3.1 ($version)")

            val sh = GLES31.glCreateShader(GLES31.GL_COMPUTE_SHADER)
            GLES20.glShaderSource(sh, SHADER)
            GLES20.glCompileShader(sh)
            val ok = IntArray(1)
            GLES20.glGetShaderiv(sh, GLES20.GL_COMPILE_STATUS, ok, 0)
            if (ok[0] == 0) throw IllegalStateException("shader: ${GLES20.glGetShaderInfoLog(sh)}")
            val prog = GLES20.glCreateProgram()
            GLES20.glAttachShader(prog, sh)
            GLES20.glLinkProgram(prog)
            GLES20.glGetProgramiv(prog, GLES20.GL_LINK_STATUS, ok, 0)
            if (ok[0] == 0) throw IllegalStateException("shader: ${GLES20.glGetProgramInfoLog(prog)}")

            val buf = IntArray(1)
            GLES20.glGenBuffers(1, buf, 0)
            GLES20.glBindBuffer(GLES31.GL_SHADER_STORAGE_BUFFER, buf[0])
            GLES20.glBufferData(GLES31.GL_SHADER_STORAGE_BUFFER, N * 16, null, GLES30.GL_DYNAMIC_COPY)
            GLES30.glBindBufferBase(GLES31.GL_SHADER_STORAGE_BUFFER, 0, buf[0])
            GLES20.glUseProgram(prog)
            while (!stop.get()) {
                GLES31.glDispatchCompute(N / 64, 1, 1)
                GLES20.glFinish() // one batch at a time: stops quickly
            }
            GLES20.glDeleteBuffers(1, buf, 0)
            GLES20.glDeleteProgram(prog)
            GLES20.glDeleteShader(sh)
        } finally {
            EGL14.eglMakeCurrent(dpy, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_CONTEXT)
            if (surf != EGL14.EGL_NO_SURFACE) EGL14.eglDestroySurface(dpy, surf)
            if (ctx != EGL14.EGL_NO_CONTEXT) EGL14.eglDestroyContext(dpy, ctx)
            // no eglTerminate: the display is shared with the app's own drawing
            EGL14.eglReleaseThread()
        }
    }
}
