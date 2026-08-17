package com.hupu.crawler.ui

import android.app.Application
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.hupu.crawler.HupuApp
import com.hupu.crawler.HupuNative
import com.hupu.crawler.service.EventBus
import com.hupu.crawler.service.HupuForegroundService
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.time.LocalTime
import java.time.format.DateTimeFormatter

enum class FeatureTab(val title: String, val panel: String) {
    AutoReply("自动回复", "auto_reply"),
    PrivateMessage("私信", "pm"),
    PmAutoReply("私信监听", "pm_ar"),
    InboxAutoReply("消息回复", "inbox"),
}

class MainViewModel(app: Application) : AndroidViewModel(app) {
    val cookie = mutableStateOf("")
    val cookieOk = mutableStateOf(false)
    val cookieSummary = mutableStateOf("")
    val selectedTab = mutableStateOf(FeatureTab.PmAutoReply)
    val statusMessage = mutableStateOf("")

    // 自动回复
    val replyThreadUrl = mutableStateOf("")
    val replyTargetPid = mutableStateOf("")
    val replyMessages = mutableStateOf("收到了\n在的")
    val replyInterval = mutableStateOf("60")

    // 私信
    val pmTarget = mutableStateOf("118882239")
    val pmDeviceId = mutableStateOf("")
    val pmMessages = mutableStateOf("你好")

    // 私信监听
    val pmArTargets = mutableStateOf("118882239")
    val pmArDeviceId = mutableStateOf("")
    val pmArMessages = mutableStateOf("收到了，马上回你。")
    val pmArPollSecs = mutableStateOf("5")

    // 消息回复
    val inboxTargets = mutableStateOf("118882239")
    val inboxMessages = mutableStateOf("看到了")
    val inboxPollSecs = mutableStateOf("30")

    private val logsByPanel = FeatureTab.entries.associateWith {
        mutableStateListOf<String>()
    }

    private val eventListener: (String) -> Unit = { json ->
        parseEvents(json)
    }

    init {
        EventBus.subscribe(eventListener)
        viewModelScope.launch { loadConfigIfExists() }
    }

    override fun onCleared() {
        EventBus.unsubscribe(eventListener)
        super.onCleared()
    }

    fun logsFor(tab: FeatureTab): List<String> = logsByPanel[tab]?.toList().orEmpty()

    fun clearLogs(tab: FeatureTab) {
        logsByPanel[tab]?.clear()
    }

    private fun appendLog(panel: String, message: String) {
        val tab = FeatureTab.entries.firstOrNull { it.panel == panel } ?: return
        val line = "[${LocalTime.now().format(timeFmt)}] $message"
        logsByPanel[tab]?.add(line)
        while ((logsByPanel[tab]?.size ?: 0) > 300) {
            logsByPanel[tab]?.removeAt(0)
        }
    }

    fun confirmCookie() {
        val result = HupuNative.validateCookie(cookie.value.trim())
        if (HupuNative.isError(result)) {
            cookieOk.value = false
            statusMessage.value = HupuNative.errorMessage(result)
            return
        }
        cookieOk.value = true
        cookieSummary.value = result
        statusMessage.value = "Cookie 有效"
        saveConfig()
    }

    fun saveConfig() {
        viewModelScope.launch(Dispatchers.IO) {
            val json = buildConfigJson()
            val path = HupuApp.instance.configFile.absolutePath
            val result = HupuNative.saveConfigJson(path, json)
            withContext(Dispatchers.Main) {
                statusMessage.value = if (HupuNative.isError(result)) {
                    HupuNative.errorMessage(result)
                } else {
                    "配置已保存"
                }
            }
        }
    }

    private suspend fun loadConfigIfExists() {
        val path = HupuApp.instance.configFile
        if (!path.isFile) return
        val result = withContext(Dispatchers.IO) {
            HupuNative.loadConfigJson(path.absolutePath)
        }
        if (HupuNative.isError(result)) return
        try {
            val root = JSONObject(result)
            cookie.value = root.optString("cookie", "")
            val auto = root.optJSONObject("auto_reply")
            if (auto != null) {
                replyThreadUrl.value = auto.optString("thread_url", "")
                replyTargetPid.value = auto.optString("target_pid", "")
                replyMessages.value = auto.optJSONArray("messages")?.joinLines() ?: replyMessages.value
                replyInterval.value = auto.optLong("interval_secs", 60).toString()
            }
            val pm = root.optJSONObject("private_message")
            if (pm != null) {
                pmTarget.value = pm.optString("target_user", pmTarget.value)
                pmDeviceId.value = pm.optString("device_id", "")
                pmMessages.value = pm.optJSONArray("messages")?.joinLines() ?: pmMessages.value
            }
            val pmAr = root.optJSONObject("pm_auto_reply")
            if (pmAr != null) {
                pmArTargets.value = pmAr.optJSONArray("target_puids")?.joinLines() ?: pmArTargets.value
                pmArDeviceId.value = pmAr.optString("device_id", "")
                pmArMessages.value = pmAr.optJSONArray("messages")?.joinLines() ?: pmArMessages.value
                pmArPollSecs.value = pmAr.optLong("poll_interval_secs", 5).toString()
            }
            val inbox = root.optJSONObject("inbox_auto_reply")
            if (inbox != null) {
                inboxTargets.value = inbox.optJSONArray("target_puids")?.joinLines() ?: inboxTargets.value
                inboxMessages.value = inbox.optJSONArray("messages")?.joinLines() ?: inboxMessages.value
                inboxPollSecs.value = inbox.optLong("poll_interval_secs", 30).toString()
            }
            if (cookie.value.isNotBlank()) {
                confirmCookie()
            }
        } catch (_: Exception) {
        }
    }

    fun startCurrentTask() {
        if (!cookieOk.value) {
            statusMessage.value = "请先确认 Cookie"
            return
        }
        HupuForegroundService.start(getApplication())
        val configJson = when (selectedTab.value) {
            FeatureTab.AutoReply -> buildAutoReplyConfig()
            FeatureTab.PrivateMessage -> {
                statusMessage.value = "私信定时发送请后续版本支持，当前请用桌面端"
                return
            }
            FeatureTab.PmAutoReply -> buildPmAutoReplyConfig()
            FeatureTab.InboxAutoReply -> buildInboxAutoReplyConfig()
        }
        val result = when (selectedTab.value) {
            FeatureTab.AutoReply -> HupuNative.startAutoReply(configJson)
            FeatureTab.PmAutoReply -> HupuNative.startPmAutoReply(configJson)
            FeatureTab.InboxAutoReply -> HupuNative.startInboxAutoReply(configJson)
            else -> return
        }
        statusMessage.value = if (HupuNative.isError(result)) {
            HupuNative.errorMessage(result)
        } else {
            "${selectedTab.value.title} 已启动"
        }
        saveConfig()
    }

    fun stopCurrentTask() {
        when (selectedTab.value) {
            FeatureTab.AutoReply -> HupuNative.stopAutoReply()
            FeatureTab.PmAutoReply -> HupuNative.stopPmAutoReply()
            FeatureTab.InboxAutoReply -> HupuNative.stopInboxAutoReply()
            FeatureTab.PrivateMessage -> {}
        }
        statusMessage.value = "已请求停止"
    }

    fun stopAll() {
        HupuNative.stopAll()
        HupuForegroundService.stop(getApplication())
        statusMessage.value = "已全部停止"
    }

    private fun parseEvents(json: String) {
        if (json.isBlank() || json == "[]") return
        try {
            val arr = JSONArray(json)
            for (i in 0 until arr.length()) {
                val obj = arr.getJSONObject(i)
                when (obj.optString("kind")) {
                    "log" -> appendLog(obj.optString("panel"), obj.optString("message"))
                    "task_stopped" -> appendLog(
                        obj.optString("panel"),
                        "任务结束，共处理 ${obj.optInt("sent")} 条",
                    )
                }
            }
        } catch (_: Exception) {
        }
    }

    private fun buildConfigJson(): String {
        val root = JSONObject()
        root.put("cookie", cookie.value.trim())
        root.put("auto_reply", JSONObject(buildAutoReplyConfig()))
        root.put("private_message", JSONObject(buildPrivateMessageConfig()))
        root.put("pm_auto_reply", JSONObject(buildPmAutoReplyConfig()))
        root.put("inbox_auto_reply", JSONObject(buildInboxAutoReplyConfig()))
        root.put("side_tab", selectedTab.value.panel)
        return root.toString()
    }

    private fun buildAutoReplyConfig(): String = JSONObject()
        .put("cookie", cookie.value.trim())
        .put("thread_url", replyThreadUrl.value.trim())
        .put("target_pid", replyTargetPid.value.trim())
        .put("messages", linesToArray(replyMessages.value))
        .put("interval_secs", replyInterval.value.toLongOrNull() ?: 60)
        .put("max_count", 0)
        .put("rotate_messages", true)
        .put("stop_on_error", false)
        .toString()

    private fun buildPrivateMessageConfig(): String = JSONObject()
        .put("cookie", cookie.value.trim())
        .put("target_user", pmTarget.value.trim())
        .put("device_id", pmDeviceId.value.trim())
        .put("messages", linesToArray(pmMessages.value))
        .put("interval_secs", 120)
        .put("max_count", 0)
        .put("rotate_messages", true)
        .put("stop_on_error", false)
        .toString()

    private fun buildPmAutoReplyConfig(): String = JSONObject()
        .put("cookie", cookie.value.trim())
        .put("device_id", pmArDeviceId.value.trim().ifBlank { pmDeviceId.value.trim() })
        .put("messages", linesToArray(pmArMessages.value))
        .put("poll_interval_secs", pmArPollSecs.value.toLongOrNull() ?: 5)
        .put("rotate_messages", true)
        .put("stop_on_error", false)
        .put("skip_existing_on_start", true)
        .put("target_puids", linesToArray(pmArTargets.value))
        .toString()

    private fun buildInboxAutoReplyConfig(): String = JSONObject()
        .put("cookie", cookie.value.trim())
        .put("tab_key", 2)
        .put("messages", linesToArray(inboxMessages.value))
        .put("poll_interval_secs", inboxPollSecs.value.toLongOrNull() ?: 30)
        .put("rotate_messages", true)
        .put("stop_on_error", false)
        .put("skip_existing_on_start", true)
        .put("target_puids", linesToArray(inboxTargets.value))
        .toString()

    companion object {
        private val timeFmt = DateTimeFormatter.ofPattern("HH:mm:ss")
    }
}

private fun JSONArray.joinLines(): String = buildString {
    for (i in 0 until length()) {
        if (i > 0) append('\n')
        append(optString(i))
    }
}

private fun linesToArray(text: String): JSONArray {
    val arr = JSONArray()
    text.lines().map { it.trim() }.filter { it.isNotEmpty() }.forEach { arr.put(it) }
    return arr
}
