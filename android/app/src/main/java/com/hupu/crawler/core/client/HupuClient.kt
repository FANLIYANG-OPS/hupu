package com.hupu.crawler.core.client

import com.hupu.crawler.core.util.CookieUtils
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.json.JSONObject
import java.util.concurrent.TimeUnit

class HupuClient private constructor(val cookie: String?) {
    private val http = OkHttpClient.Builder()
        .connectTimeout(30, TimeUnit.SECONDS)
        .readTimeout(30, TimeUnit.SECONDS)
        .writeTimeout(30, TimeUnit.SECONDS)
        .build()

    companion object {
        private const val UA =
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36"

        fun withCookie(cookie: String?): HupuClient {
            val c = cookie?.trim()?.takeIf { it.isNotEmpty() }
            return HupuClient(c)
        }
    }

    suspend fun getText(url: String): String = withContext(Dispatchers.IO) {
        val builder = Request.Builder().url(url).header("User-Agent", UA)
        cookie?.let { builder.header("Cookie", it) }
        val resp = http.newCall(builder.build()).execute()
        val body = resp.body?.string() ?: ""
        if (!resp.isSuccessful) error("HTTP ${resp.code}: $body")
        body
    }

    suspend fun getJson(url: String, referer: String): JSONObject = withContext(Dispatchers.IO) {
        val origin = if (referer.contains("my.hupu.com")) "https://my.hupu.com" else "https://bbs.hupu.com"
        val builder = Request.Builder()
            .url(url)
            .header("User-Agent", UA)
            .header("Accept", "application/json, text/plain, */*")
            .header("Accept-Language", "zh-CN,zh;q=0.9,en;q=0.8")
            .header("Origin", origin)
            .header("Referer", referer)
        cookie?.let {
            builder.header("Cookie", it)
            CookieUtils.extractValue(it, "csrfToken")?.let { csrf ->
                builder.header("csrfToken", csrf)
            }
        }
        val resp = http.newCall(builder.build()).execute()
        val text = resp.body?.string() ?: ""
        if (!resp.isSuccessful) error("HTTP ${resp.code}: $text")
        JSONObject(text)
    }

    suspend fun postJson(url: String, referer: String, body: JSONObject): JSONObject =
        withContext(Dispatchers.IO) {
            val origin = if (referer.contains("my.hupu.com")) "https://my.hupu.com" else "https://bbs.hupu.com"
            val builder = Request.Builder()
                .url(url)
                .post(body.toString().toRequestBody("application/json".toMediaType()))
                .header("User-Agent", UA)
                .header("Content-Type", "application/json")
                .header("Origin", origin)
                .header("Referer", referer)
            cookie?.let {
                builder.header("Cookie", it)
                CookieUtils.extractValue(it, "csrfToken")?.let { csrf ->
                    builder.header("csrfToken", csrf)
                }
            }
            val resp = try {
                http.newCall(builder.build()).execute()
            } catch (e: Exception) {
                throw Exception("POST 请求发送失败 ($url): ${e.message}", e)
            }
            val text = resp.body?.string() ?: ""
            if (!resp.isSuccessful) {
                val snippet = if (text.length > 800) text.take(800) + "…(${text.length} 字符)" else text
                error("POST HTTP ${resp.code} ($url): $snippet")
            }
            try {
                JSONObject(text)
            } catch (e: Exception) {
                val snippet = if (text.length > 800) text.take(800) + "…(${text.length} 字符)" else text
                error("POST JSON 解析失败 ($url): ${e.message}; body=$snippet")
            }
        }
}
