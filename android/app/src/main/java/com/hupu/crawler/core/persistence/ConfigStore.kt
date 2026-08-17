package com.hupu.crawler.core.persistence

import com.hupu.crawler.core.model.AccountConfig
import com.hupu.crawler.core.model.AutoReplyConfig
import com.hupu.crawler.core.model.PmAutoReplyConfig
import com.hupu.crawler.core.model.PrivateMessageConfig
import com.hupu.crawler.core.util.JsonUtils
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

object ConfigStore {
    fun load(path: File): JSONObject? {
        if (!path.isFile) return null
        return JSONObject(path.readText())
    }

    fun save(path: File, json: JSONObject) {
        path.parentFile?.mkdirs()
        path.writeText(json.toString(2))
    }

    fun parseAccount(obj: JSONObject?): AccountConfig {
        val account = obj ?: JSONObject()
        return AccountConfig(
            cookie = account.optString("cookie", ""),
            deviceId = account.optString("device_id", ""),
            targetPuids = jsonArrayToList(account.optJSONArray("target_puids")),
        )
    }

    /** 兼容旧版：顶层 cookie 与各子配置中的 cookie/deviceId/PUID。 */
    fun migrateRoot(root: JSONObject): JSONObject {
        if (root.has("account")) {
            return root
        }
        val migrated = JSONObject(root.toString())
        val cookie = migrated.optString("cookie", "")
        val pm = migrated.optJSONObject("private_message")
        val pmAr = migrated.optJSONObject("pm_auto_reply")
        val inbox = migrated.optJSONObject("inbox_auto_reply")
        val deviceId = pm?.optString("device_id", "")
            ?: pmAr?.optString("device_id", "")
            ?: ""
        val targets = linkedSetOf<String>()
        pm?.optString("target_user", "")?.takeIf { it.isNotBlank() }?.let { targets.add(it) }
        listOf(pmAr, inbox).forEach { section ->
            section?.optJSONArray("target_puids")?.let { arr ->
                for (i in 0 until arr.length()) {
                    arr.optString(i).takeIf { it.isNotBlank() }?.let { targets.add(it) }
                }
            }
        }
        if (cookie.isBlank()) {
            listOf("auto_reply", "private_message", "pm_auto_reply", "inbox_auto_reply").forEach { key ->
                migrated.optJSONObject(key)?.optString("cookie")?.takeIf { it.isNotBlank() }?.let {
                    migrated.put(
                        "account",
                        JSONObject()
                            .put("cookie", it)
                            .put("device_id", deviceId)
                            .put("target_puids", JSONArray(targets.toList())),
                    )
                    migrated.remove("cookie")
                    return migrated
                }
            }
        }
        migrated.put(
            "account",
            JSONObject()
                .put("cookie", cookie)
                .put("device_id", deviceId)
                .put("target_puids", JSONArray(targets.toList())),
        )
        migrated.remove("cookie")
        return migrated
    }

    fun parseAutoReply(obj: JSONObject, account: AccountConfig): AutoReplyConfig = AutoReplyConfig(
        cookie = account.cookie,
        threadUrl = obj.optString("thread_url", ""),
        targetPid = obj.optString("target_pid", ""),
        messages = jsonArrayToList(obj.optJSONArray("messages")),
        intervalSecs = obj.optLong("interval_secs", 60),
        maxCount = obj.optInt("max_count", 0),
        rotateMessages = obj.optBoolean("rotate_messages", true),
        stopOnError = obj.optBoolean("stop_on_error", false),
    )

    fun parsePrivateMessage(obj: JSONObject, account: AccountConfig): PrivateMessageConfig =
        PrivateMessageConfig(
            cookie = account.cookie,
            targetUser = account.targetPuids.firstOrNull().orEmpty(),
            deviceId = account.deviceId,
            messages = jsonArrayToList(obj.optJSONArray("messages")),
            intervalSecs = obj.optLong("interval_secs", 120),
            maxCount = obj.optInt("max_count", 0),
            rotateMessages = obj.optBoolean("rotate_messages", true),
            stopOnError = obj.optBoolean("stop_on_error", false),
        )

    fun parsePmAutoReply(obj: JSONObject, account: AccountConfig): PmAutoReplyConfig = PmAutoReplyConfig(
        cookie = account.cookie,
        deviceId = account.deviceId,
        messages = jsonArrayToList(obj.optJSONArray("messages")),
        pollIntervalSecs = obj.optLong("poll_interval_secs", 5),
        rotateMessages = obj.optBoolean("rotate_messages", true),
        stopOnError = obj.optBoolean("stop_on_error", false),
        skipExistingOnStart = obj.optBoolean("skip_existing_on_start", true),
        targetPuids = account.targetPuids,
    )

    private fun jsonArrayToList(arr: JSONArray?): List<String> {
        if (arr == null) return emptyList()
        return buildList {
            for (i in 0 until arr.length()) {
                val s = arr.optString(i).trim()
                if (s.isNotEmpty()) add(s)
            }
        }
    }
}
