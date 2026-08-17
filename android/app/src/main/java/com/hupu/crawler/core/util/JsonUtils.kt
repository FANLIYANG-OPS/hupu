package com.hupu.crawler.core.util

import org.json.JSONArray
import org.json.JSONObject

object JsonUtils {
    private val htmlTagRegex = Regex("<[^>]+>")

    fun stripHtml(s: String): String = htmlTagRegex.replace(s, "").trim()

    fun jsonStr(obj: JSONObject, key: String): String? {
        if (!obj.has(key) || obj.isNull(key)) return null
        return when (val v = obj.get(key)) {
            is String -> v.takeIf { it.isNotEmpty() }
            is Number -> v.toString()
            else -> null
        }
    }

    fun jsonU32(obj: JSONObject, key: String): Int {
        if (!obj.has(key) || obj.isNull(key)) return 0
        return when (val v = obj.get(key)) {
            is Number -> v.toInt()
            is String -> v.toIntOrNull() ?: 0
            else -> 0
        }
    }

    fun jsonU64(obj: JSONObject, key: String): Long {
        if (!obj.has(key) || obj.isNull(key)) return 0L
        return when (val v = obj.get(key)) {
            is Number -> v.toLong()
            is String -> v.toLongOrNull() ?: 0L
            else -> 0L
        }
    }

    fun linesToArray(text: String): JSONArray {
        val arr = JSONArray()
        text.lines().map { it.trim() }.filter { it.isNotEmpty() }.forEach { arr.put(it) }
        return arr
    }

    fun arrayToLines(arr: JSONArray?): String {
        if (arr == null) return ""
        return buildString {
            for (i in 0 until arr.length()) {
                if (i > 0) append('\n')
                append(arr.optString(i))
            }
        }
    }
}
