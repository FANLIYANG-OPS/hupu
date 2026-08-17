package com.hupu.crawler.core.util

import android.app.Application
import android.os.Build
import java.io.File
import java.io.PrintWriter
import java.io.StringWriter
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

object CrashLogger {
    private const val LOG_NAME = "crash.log"

    fun install(app: Application) {
        val previous = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { thread, throwable ->
            try {
                appendCrash(app, thread, throwable)
            } catch (_: Exception) {
            }
            previous?.uncaughtException(thread, throwable)
        }
    }

    fun logFile(app: Application): File = File(app.filesDir, LOG_NAME)

    fun read(app: Application): String? {
        val file = logFile(app)
        if (!file.isFile) return null
        return file.readText().trim().takeIf { it.isNotEmpty() }
    }

    fun clear(app: Application) {
        logFile(app).delete()
    }

    private fun appendCrash(app: Application, thread: Thread, throwable: Throwable) {
        val file = logFile(app)
        val time = SimpleDateFormat("yyyy-MM-dd HH:mm:ss", Locale.getDefault()).format(Date())
        val sw = StringWriter()
        throwable.printStackTrace(PrintWriter(sw))
        val header = buildString {
            appendLine("===== CRASH $time =====")
            appendLine("Android ${Build.VERSION.RELEASE} (API ${Build.VERSION.SDK_INT})")
            appendLine("Device: ${Build.MANUFACTURER} ${Build.MODEL}")
            appendLine("Thread: ${thread.name}")
            appendLine(sw.toString())
            appendLine()
        }
        file.appendText(header)
    }
}
