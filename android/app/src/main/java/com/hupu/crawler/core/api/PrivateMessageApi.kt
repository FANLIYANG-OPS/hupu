package com.hupu.crawler.core.api

import com.hupu.crawler.core.client.HupuClient
import com.hupu.crawler.core.model.PrivateMessageResult
import com.hupu.crawler.core.model.PrivateMessageSendError
import com.hupu.crawler.core.model.PrivateMessageTarget
import com.hupu.crawler.core.util.CookieUtils
import com.hupu.crawler.core.util.JsonUtils
import org.json.JSONObject
import java.util.concurrent.atomic.AtomicLong

object PrivateMessageApi {
    private const val SEND_PM_URL = "https://my.hupu.com/pcmapi/pc/space/v1/sendPm"
    private val pmSerial = AtomicLong(1)

    fun finalizePmContent(base: String): String {
        val trimmed = base.trim()
        if (trimmed.isEmpty()) return ""
        return trimmed + pmSerial.getAndIncrement()
    }

    fun parseEuid(input: String): String? {
        val trimmed = input.trim()
        if (trimmed.all { it.isDigit() } && trimmed.length >= 10) return trimmed
        val regex = Regex("my\\.hupu\\.com/(\\d+)")
        return regex.find(trimmed)?.groupValues?.get(1)
    }

    fun parseUserTarget(input: String): Pair<TargetKind, String> {
        val trimmed = input.trim()
        require(trimmed.isNotEmpty()) { "用户 ID 不能为空" }
        parseEuid(trimmed)?.let { euid ->
            if (trimmed.contains("my.hupu.com") || euid.length >= 12) {
                return TargetKind.EUID to euid
            }
        }
        if (trimmed.all { it.isDigit() }) {
            return TargetKind.PUID to trimmed
        }
        error("无法解析用户 ID，请填写 puid 或个人主页 URL/euid")
    }

    suspend fun resolveTarget(client: HupuClient, input: String): PrivateMessageTarget {
        val (kind, id) = parseUserTarget(input)
        return when (kind) {
            TargetKind.PUID -> PrivateMessageTarget(puid = id)
            TargetKind.EUID -> {
                val profile = UserApi.fetchUserProfile(client, id)
                require(profile.puid.isNotEmpty()) { "用户资料中缺少 puid" }
                PrivateMessageTarget(
                    puid = profile.puid,
                    euid = profile.euid,
                    nickname = profile.nickname,
                )
            }
        }
    }

    fun resolveDeviceId(configured: String, cookie: String?): String {
        val trimmed = configured.trim()
        if (trimmed.isNotEmpty()) return trimmed
        if (cookie != null) {
            for (key in listOf("deviceId", "deviceid", "smid", "shumeiId")) {
                CookieUtils.extractValue(cookie, key)?.takeIf { it.isNotEmpty() }?.let { return it }
            }
        }
        return ""
    }

    suspend fun sendPrivateMessage(
        client: HupuClient,
        target: PrivateMessageTarget,
        content: String,
        deviceId: String,
    ): PrivateMessageResult {
        if (client.cookie.isNullOrBlank()) {
            throw PrivateMessageSendError.Other("未配置 Cookie，无法发送私信")
        }
        val finalContent = finalizePmContent(content)
        if (finalContent.isEmpty()) {
            throw PrivateMessageSendError.Other("私信内容不能为空")
        }
        if (finalContent.length > 500) {
            throw PrivateMessageSendError.Other("私信内容过长")
        }

        val puid = target.puid.toLongOrNull()
            ?: throw PrivateMessageSendError.Other("无效的目标 puid: ${target.puid}")

        val resolvedDeviceId = resolveDeviceId(deviceId, client.cookie)
        if (resolvedDeviceId.isEmpty()) {
            throw PrivateMessageSendError.Other(
                "缺少 deviceId。请在私信配置中填写，或从浏览器 F12 → Network → sendPm 请求的 Payload 中复制 deviceId 字段",
            )
        }

        val referer = target.euid?.let { "https://my.hupu.com/$it" }
            ?: "https://my.hupu.com/personalMessage"

        val body = JSONObject()
            .put("content", finalContent)
            .put("puid", puid)
            .put("deviceId", resolvedDeviceId)
            .put("allowLink", "1")

        val diagnostics =
            "诊断: target_puid=${target.puid}, deviceId=${maskSecret(resolvedDeviceId)} (${resolvedDeviceId.length} 字符), " +
                "csrfToken=${if (CookieUtils.extractValue(client.cookie.orEmpty(), "csrfToken").isNullOrBlank()) "无" else "有"}, " +
                "referer=$referer, content_len=${finalContent.length}"

        val env = try {
            client.postJson(SEND_PM_URL, referer, body)
        } catch (e: Exception) {
            throw PrivateMessageSendError.Other("${e.message}; $diagnostics")
        }

        val code = env.optInt("code")
        if (code != 1 && code != 200) {
            val internal = env.optString("internalCode", "")
            val msg = env.optString("msg", "code=$code")
            if (internal == "PC060001" || msg.contains("重复发送")) {
                throw PrivateMessageSendError.Duplicate
            }
            throw PrivateMessageSendError.Other("发送私信失败: $msg (internalCode=$internal); $diagnostics")
        }

        val data = env.optJSONObject("data")
        val msgId = data?.let {
            JsonUtils.jsonStr(it, "msgId")
                ?: JsonUtils.jsonStr(it, "insert_id")
                ?: JsonUtils.jsonStr(it, "messageId")
                ?: JsonUtils.jsonStr(it, "id")
        } ?: "?"
        val message = env.optString("msg").takeIf { it.isNotEmpty() } ?: "私信发送成功"
        return PrivateMessageResult(message, msgId)
    }

    enum class TargetKind { PUID, EUID }

    private fun maskSecret(s: String): String = when {
        s.isEmpty() -> "缺失"
        s.length <= 12 -> "***"
        else -> "${s.take(6)}…${s.takeLast(4)}"
    }
}

data class UserProfile(
    val euid: String,
    val puid: String,
    val nickname: String,
)

object UserApi {
    private const val SPACE_BASE = "https://my.hupu.com/pcmapi/pc/space/v1"

    suspend fun fetchUserProfile(client: HupuClient, euid: String): UserProfile {
        val url = "$SPACE_BASE/getUserInfo?euid=$euid"
        val referer = "https://my.hupu.com/$euid"
        val env = client.getJson(url, referer)
        if (env.optInt("code") != 1) {
            error("获取用户信息失败: ${env.optString("msg", "code=${env.optInt("code")}")}")
        }
        val data = env.optJSONObject("data") ?: error("用户信息为空")
        return UserProfile(
            euid = euid,
            puid = JsonUtils.jsonStr(data, "puid") ?: "",
            nickname = JsonUtils.jsonStr(data, "nickname") ?: "未知",
        )
    }
}
