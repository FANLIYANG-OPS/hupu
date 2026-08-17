package com.hupu.crawler.core.api

import com.hupu.crawler.core.client.HupuClient
import com.hupu.crawler.core.model.PmMessage
import com.hupu.crawler.core.util.CookieUtils
import com.hupu.crawler.core.util.JsonUtils
import org.json.JSONObject

object PmInboxApi {
    const val PM_PAGE_URL = "https://my.hupu.com/personalMessage"
    private const val PM_DETAIL_URL = "https://my.hupu.com/pcmapi/pc/space/v1/pm/getPmDetail"

    suspend fun fetchIncomingPmMessages(client: HupuClient, targetPuid: String): List<PmMessage> {
        return fetchPmDetail(client, targetPuid, 1, 30)
            .filter { isIncomingPm(it, targetPuid) }
    }

    suspend fun fetchPmDetail(
        client: HupuClient,
        targetPuid: String,
        pageNum: Int,
        pageSize: Int,
    ): List<PmMessage> {
        val selfPuid = client.cookie?.let { CookieUtils.parseLoginPuid(it) } ?: ""
        val body = JSONObject()
            .put("fromPuid", targetPuid)
            .put("page", JSONObject().put("pageNum", pageNum).put("pageSize", pageSize))

        val env = client.postJson(PM_DETAIL_URL, PM_PAGE_URL, body)
        ensureOk(env, "getPmDetail")
        val data = env.optJSONObject("data") ?: error("getPmDetail 响应为空")
        return parsePmDetailList(data, selfPuid)
    }

    fun isIncomingPm(msg: PmMessage, targetPuid: String): Boolean {
        return !msg.isSelf && msg.content.isNotEmpty() && msg.fromPuid == targetPuid
    }

    private fun ensureOk(env: JSONObject, api: String) {
        val code = env.optInt("code")
        if (code == 1 || code == 200) return
        val msg = env.optString("msg", "unknown")
        val internal = env.optString("internalCode", "")
        error("$api 失败: $msg ($internal)")
    }

    private fun parsePmDetailList(data: JSONObject, selfPuid: String): List<PmMessage> {
        val list = data.optJSONArray("pmDetailList") ?: return emptyList()
        return buildList {
            for (i in 0 until list.length()) {
                parsePmDetailItem(list.getJSONObject(i), selfPuid)?.let { add(it) }
            }
        }
    }

    private fun parsePmDetailItem(item: JSONObject, selfPuid: String): PmMessage? {
        val sender = JsonUtils.jsonStr(item, "puid") ?: return null
        val content = JsonUtils.stripHtml(JsonUtils.jsonStr(item, "content") ?: "")
        if (content.isEmpty()) return null
        val isSelf = selfPuid.isNotEmpty() && sender == selfPuid
        val msgId = JsonUtils.jsonStr(item, "pmid")
            ?: JsonUtils.jsonStr(item, "msgId")
            ?: "$sender:${JsonUtils.jsonU64(item, "createTime")}"
        val nickname = JsonUtils.jsonStr(item, "nickName")
            ?: JsonUtils.jsonStr(item, "nickname")
            ?: ""
        return PmMessage(msgId, sender, nickname, content, isSelf)
    }
}
