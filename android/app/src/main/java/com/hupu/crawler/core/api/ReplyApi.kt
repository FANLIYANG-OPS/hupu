package com.hupu.crawler.core.api

import com.hupu.crawler.core.client.HupuClient
import com.hupu.crawler.core.model.ReplyResult
import com.hupu.crawler.core.model.ThreadMeta
import com.hupu.crawler.core.util.JsonUtils
import org.json.JSONObject

object ReplyApi {
    private const val CREATE_REPLY_URL = "https://bbs.hupu.com/pcmapi/pc/bbs/v1/createReply"

    fun parseTidFromUrl(url: String): String {
        val regex = Regex("/(\\d+)(?:-\\d+)?\\.html")
        return regex.find(url)?.groupValues?.get(1)
            ?: error("无法从 URL 解析 tid: $url")
    }

    suspend fun fetchThreadMeta(client: HupuClient, threadUrl: String): ThreadMeta {
        val tid = parseTidFromUrl(threadUrl)
        val url = "https://bbs.hupu.com/$tid.html"
        val html = client.getText(url)
        val jsonStr = extractNextData(html)
        val root = JSONObject(jsonStr)
        val thread = root.getJSONObject("props").getJSONObject("pageProps")
            .getJSONObject("detail").getJSONObject("thread")

        val title = JsonUtils.jsonStr(thread, "title") ?: ""
        val fid = jsonU32Field(thread, "fid")
            ?: thread.optJSONObject("topic")?.let { jsonU32Field(it, "fid") }
            ?: error("fid 不存在")
        val topicId = jsonU32Field(thread, "topicId")
            ?: thread.optJSONObject("topic")?.let { jsonU32Field(it, "topicId") }
            ?: error("topicId 不存在")

        return ThreadMeta(tid, fid, topicId, title)
    }

    suspend fun createReply(
        client: HupuClient,
        meta: ThreadMeta,
        targetPid: String,
        content: String,
    ): ReplyResult {
        require(!client.cookie.isNullOrBlank()) { "未配置 Cookie，无法发帖" }
        val text = content.trim()
        require(text.isNotEmpty()) { "回复内容不能为空" }

        val htmlContent = if (text.startsWith("<p>")) text else "<p>$text</p>"
        val referer = "https://bbs.hupu.com/${meta.tid}.html"
        val body = JSONObject()
            .put("fid", meta.fid)
            .put("topicId", meta.topicId)
            .put("videoCover", "")
            .put("videoUrl", "")
            .put("videoSource", "")
            .put("videoPreview", "")
            .put("content", htmlContent)
            .put("shumeiId", "")
            .put("deviceid", "")
            .put("quoteId", targetPid)
            .put("tid", meta.tid)
            .put("pid", targetPid)
            .put("data", JSONObject().put("atc_content", htmlContent))

        val resp = client.postJson(CREATE_REPLY_URL, referer, body)
        val code = resp.optInt("code")
        if (code != 1 && code != 200) {
            val msg = resp.optString("msg", "code=$code")
            val internal = resp.optString("internalCode", "")
            error("回复失败: $msg (internalCode=$internal)")
        }

        val data = resp.optJSONObject("data")
        val pid = data?.let { JsonUtils.jsonStr(it, "pid") } ?: "?"
        val toast = data?.optString("toastMsg")?.takeIf { it.isNotEmpty() } ?: "回复成功"
        return ReplyResult(pid, toast)
    }

    private fun extractNextData(html: String): String {
        val marker = """<script id="__NEXT_DATA__" type="application/json">"""
        val start = html.indexOf(marker)
        require(start >= 0) { "未找到 __NEXT_DATA__" }
        val rest = html.substring(start + marker.length)
        val end = rest.indexOf("</script>").let { if (it < 0) rest.length else it }
        return rest.substring(0, end).trim()
    }

    private fun jsonU32Field(obj: JSONObject, key: String): Int? {
        if (!obj.has(key) || obj.isNull(key)) return null
        return when (val v = obj.get(key)) {
            is Number -> v.toInt()
            is String -> v.toIntOrNull()
            else -> null
        }
    }
}
