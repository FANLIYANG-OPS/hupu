package com.hupu.crawler.core.persistence

import android.content.Context
import org.json.JSONObject

object DefaultConfigLoader {
    private const val ASSET_NAME = "default-hupu-config.json"

    fun load(context: Context): JSONObject? = try {
        val text = context.assets.open(ASSET_NAME).bufferedReader().use { it.readText() }
        JSONObject(text)
    } catch (_: Exception) {
        null
    }
}
