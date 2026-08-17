package com.hupu.crawler

import android.app.Application
import com.hupu.crawler.core.util.CrashLogger
import java.io.File

class HupuApp : Application() {
    lateinit var configFile: File
        private set

    override fun onCreate() {
        super.onCreate()
        instance = this
        CrashLogger.install(this)
        configFile = File(filesDir, "hupu-config.json")
    }

    companion object {
        lateinit var instance: HupuApp
            private set
    }
}
