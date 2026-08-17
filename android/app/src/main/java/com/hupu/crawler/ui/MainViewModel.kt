package com.hupu.crawler.ui

import android.app.Application
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.hupu.crawler.HupuApp
import com.hupu.crawler.core.persistence.ConfigManager
import com.hupu.crawler.core.persistence.ConfigStore
import com.hupu.crawler.core.persistence.DefaultConfigLoader
import com.hupu.crawler.core.task.TaskManager
import com.hupu.crawler.core.util.CookieUtils
import com.hupu.crawler.core.util.CrashLogger
import com.hupu.crawler.core.util.JsonUtils
import com.hupu.crawler.service.EventBus
import com.hupu.crawler.service.HupuForegroundService
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

class MainViewModel(app: Application) : AndroidViewModel(app) {
    val showMain = mutableStateOf(false)
    val cookie = mutableStateOf("")
    val deviceId = mutableStateOf("")
    val targetPuids = mutableStateOf("118882239")
    val cookieOk = mutableStateOf(false)
    val cookieSummary = mutableStateOf("")
    val selectedTab = mutableStateOf(FeatureTab.PmAutoReply)
    val statusMessage = mutableStateOf("")
    val crashLogText = mutableStateOf<String?>(null)

    val replyThreadUrl = mutableStateOf("")
    val replyTargetPid = mutableStateOf("")
    val replyMessages = mutableStateOf("收到了\n在的")
    val replyInterval = mutableStateOf("60")
    val replyRotateMessages = mutableStateOf(true)
    val replyStopOnError = mutableStateOf(false)

    val pmMessages = mutableStateOf("你好")
    val pmInterval = mutableStateOf("120")
    val pmRotateMessages = mutableStateOf(true)
    val pmStopOnError = mutableStateOf(false)

    val pmArMessages = mutableStateOf("收到了，马上回你。")
    val pmArPollSecs = mutableStateOf("5")
    val pmArRotateMessages = mutableStateOf(true)
    val pmArStopOnError = mutableStateOf(false)
    val pmArSkipExisting = mutableStateOf(true)

    private val logsByPanel = FeatureTab.entries.associateWith {
        mutableStateListOf<String>()
    }

    private val eventListener: (String) -> Unit = { json -> parseEvents(json) }

    init {
        crashLogText.value = CrashLogger.read(getApplication())
        EventBus.subscribe(eventListener)
        viewModelScope.launch { loadConfigIfExists() }
    }

    fun clearCrashLog() {
        CrashLogger.clear(getApplication())
        crashLogText.value = null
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
        val line = "[${formatTimeNow()}] $message"
        logsByPanel[tab]?.add(line)
        while ((logsByPanel[tab]?.size ?: 0) > 300) {
            logsByPanel[tab]?.removeAt(0)
        }
    }

    fun confirmAccountAndEnter() {
        try {
            CookieUtils.validate(cookie.value.trim())
            cookieOk.value = true
            cookieSummary.value = CookieUtils.summary(cookie.value.trim())
            showMain.value = true
            statusMessage.value = "账号配置有效，已进入应用"
            saveConfig()
        } catch (e: Exception) {
            cookieOk.value = false
            statusMessage.value = e.message ?: "Cookie 无效"
        }
    }

    fun logoutAccount() {
        showMain.value = false
        cookieOk.value = false
        statusMessage.value = ""
    }

    fun useDefaultConfigAndEnter() {
        val root = DefaultConfigLoader.load(getApplication())
            ?: run {
                statusMessage.value = "默认配置不可用"
                return
            }
        applyConfigRoot(ConfigStore.migrateRoot(root))
        confirmAccountAndEnter()
    }

    fun exportConfigJson(): String = ConfigManager.exportPretty(buildConfigRoot())

    fun importConfigJson(json: String) {
        try {
            val root = ConfigManager.parseImport(json)
            applyConfigRoot(root)
            val cookieValue = cookie.value.trim()
            if (cookieValue.isNotEmpty()) {
                try {
                    CookieUtils.validate(cookieValue)
                    cookieOk.value = true
                    cookieSummary.value = CookieUtils.summary(cookieValue)
                    statusMessage.value = "配置导入成功"
                    showMain.value = true
                    saveConfig()
                } catch (e: Exception) {
                    cookieOk.value = false
                    statusMessage.value = "配置已导入，但 Cookie 无效: ${e.message}"
                }
            } else {
                statusMessage.value = "配置已导入（未包含 Cookie）"
                saveConfig()
            }
        } catch (e: Exception) {
            statusMessage.value = when (e.message) {
                "配置不能为空" -> "配置不能为空"
                else -> "导入失败: ${e.message ?: "JSON 格式错误"}"
            }
        }
    }

    fun copyToClipboard(text: String) {
        if (text.isBlank()) return
        val cm = getApplication<Application>().getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        cm.setPrimaryClip(ClipData.newPlainText("hupu_config", text))
        statusMessage.value = "已复制到剪贴板"
    }

    fun saveConfig() {
        viewModelScope.launch(Dispatchers.IO) {
            try {
                ConfigStore.save(HupuApp.instance.configFile, buildConfigRoot())
                withContext(Dispatchers.Main) {
                    if (showMain.value) statusMessage.value = "配置已保存"
                }
            } catch (e: Exception) {
                withContext(Dispatchers.Main) {
                    statusMessage.value = "保存失败: ${e.message}"
                }
            }
        }
    }

    private suspend fun loadConfigIfExists() {
        val saved = withContext(Dispatchers.IO) {
            ConfigStore.load(HupuApp.instance.configFile)
        }
        val root = when {
            saved != null -> ConfigStore.migrateRoot(saved)
            else -> DefaultConfigLoader.load(getApplication())?.let { ConfigStore.migrateRoot(it) }
        } ?: return
        val firstRun = saved == null
        applyConfigRoot(root)
        if (firstRun) {
            withContext(Dispatchers.IO) {
                ConfigStore.save(HupuApp.instance.configFile, root)
            }
        }
        tryEnterMainIfCookieValid()
    }

    private fun tryEnterMainIfCookieValid() {
        if (cookie.value.trim().isEmpty()) {
            showMain.value = false
            return
        }
        try {
            CookieUtils.validate(cookie.value.trim())
            cookieOk.value = true
            cookieSummary.value = CookieUtils.summary(cookie.value.trim())
            showMain.value = true
        } catch (_: Exception) {
            cookieOk.value = false
            showMain.value = false
        }
    }

    private fun applyConfigRoot(root: JSONObject) {
        val account = root.optJSONObject("account")
        cookie.value = account?.optString("cookie", cookie.value) ?: root.optString("cookie", cookie.value)
        deviceId.value = account?.optString("device_id", deviceId.value).orEmpty()
        targetPuids.value = JsonUtils.arrayToLines(account?.optJSONArray("target_puids"))
            .ifEmpty { targetPuids.value }

        root.optJSONObject("auto_reply")?.let { auto ->
            replyThreadUrl.value = auto.optString("thread_url", replyThreadUrl.value)
            replyTargetPid.value = auto.optString("target_pid", replyTargetPid.value)
            replyMessages.value = JsonUtils.arrayToLines(auto.optJSONArray("messages"))
                .ifEmpty { replyMessages.value }
            replyInterval.value = auto.optLong("interval_secs", 60).toString()
            replyRotateMessages.value = auto.optBoolean("rotate_messages", true)
            replyStopOnError.value = auto.optBoolean("stop_on_error", false)
        }
        root.optJSONObject("private_message")?.let { pm ->
            pmMessages.value = JsonUtils.arrayToLines(pm.optJSONArray("messages"))
                .ifEmpty { pmMessages.value }
            pmInterval.value = pm.optLong("interval_secs", 120).toString()
            pmRotateMessages.value = pm.optBoolean("rotate_messages", true)
            pmStopOnError.value = pm.optBoolean("stop_on_error", false)
        }
        root.optJSONObject("pm_auto_reply")?.let { pmAr ->
            pmArMessages.value = JsonUtils.arrayToLines(pmAr.optJSONArray("messages"))
                .ifEmpty { pmArMessages.value }
            pmArPollSecs.value = pmAr.optLong("poll_interval_secs", 5).toString()
            pmArRotateMessages.value = pmAr.optBoolean("rotate_messages", true)
            pmArStopOnError.value = pmAr.optBoolean("stop_on_error", false)
            pmArSkipExisting.value = pmAr.optBoolean("skip_existing_on_start", true)
        }
        FeatureTab.fromDesktopSideTab(root.optString("side_tab", ""))?.let {
            selectedTab.value = it
        }
    }

    fun startCurrentTask() {
        if (!cookieOk.value) {
            statusMessage.value = "请先配置账号"
            showMain.value = false
            return
        }
        HupuForegroundService.start(getApplication())
        val root = buildConfigRoot()
        val result = when (selectedTab.value) {
            FeatureTab.AutoReply -> TaskManager.startAutoReply(root)
            FeatureTab.PrivateMessage -> TaskManager.startPrivateMessage(root)
            FeatureTab.PmAutoReply -> TaskManager.startPmAutoReply(root)
        }
        statusMessage.value = if (result.startsWith("ERROR:")) {
            result.removePrefix("ERROR:")
        } else {
            "${selectedTab.value.title} 已启动"
        }
        saveConfig()
    }

    fun stopCurrentTask() {
        when (selectedTab.value) {
            FeatureTab.AutoReply -> TaskManager.stopAutoReply()
            FeatureTab.PrivateMessage -> TaskManager.stopPrivateMessage()
            FeatureTab.PmAutoReply -> TaskManager.stopPmAutoReply()
        }
        statusMessage.value = "已请求停止"
    }

    fun stopAll() {
        TaskManager.stopAll()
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

    private fun buildAccountJson(): JSONObject = JSONObject()
        .put("cookie", cookie.value.trim())
        .put("device_id", deviceId.value.trim())
        .put("target_puids", JsonUtils.linesToArray(targetPuids.value))

    private fun buildConfigRoot(): JSONObject {
        val root = JSONObject()
        root.put("account", buildAccountJson())
        root.put("auto_reply", buildAutoReplyJson())
        root.put("private_message", buildPrivateMessageJson())
        root.put("pm_auto_reply", buildPmAutoReplyJson())
        root.put("side_tab", selectedTab.value.desktopSideTab)
        return root
    }

    private fun buildAutoReplyJson() = JSONObject()
        .put("thread_url", replyThreadUrl.value.trim())
        .put("target_pid", replyTargetPid.value.trim())
        .put("messages", JsonUtils.linesToArray(replyMessages.value))
        .put("interval_secs", replyInterval.value.toLongOrNull() ?: 60)
        .put("max_count", 0)
        .put("rotate_messages", replyRotateMessages.value)
        .put("stop_on_error", replyStopOnError.value)

    private fun buildPrivateMessageJson() = JSONObject()
        .put("messages", JsonUtils.linesToArray(pmMessages.value))
        .put("interval_secs", pmInterval.value.toLongOrNull() ?: 120)
        .put("max_count", 0)
        .put("rotate_messages", pmRotateMessages.value)
        .put("stop_on_error", pmStopOnError.value)

    private fun buildPmAutoReplyJson() = JSONObject()
        .put("messages", JsonUtils.linesToArray(pmArMessages.value))
        .put("poll_interval_secs", pmArPollSecs.value.toLongOrNull() ?: 5)
        .put("rotate_messages", pmArRotateMessages.value)
        .put("stop_on_error", pmArStopOnError.value)
        .put("skip_existing_on_start", pmArSkipExisting.value)

    private fun formatTimeNow(): String =
        SimpleDateFormat("HH:mm:ss", Locale.getDefault()).format(Date())
}
