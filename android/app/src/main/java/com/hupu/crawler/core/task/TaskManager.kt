package com.hupu.crawler.core.task

import com.hupu.crawler.core.persistence.ConfigStore
import com.hupu.crawler.service.EventBus
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import org.json.JSONObject
import java.util.concurrent.atomic.AtomicBoolean

object TaskManager {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    private var autoReplyJob: Job? = null
    private var privateMessageJob: Job? = null
    private var pmAutoReplyJob: Job? = null

    private val autoReplyCancel = AtomicBoolean(false)
    private val privateMessageCancel = AtomicBoolean(false)
    private val pmAutoReplyCancel = AtomicBoolean(false)

    fun isAnyRunning(): Boolean =
        autoReplyJob?.isActive == true ||
            privateMessageJob?.isActive == true ||
            pmAutoReplyJob?.isActive == true

    fun startAutoReply(root: JSONObject): String = try {
        if (autoReplyJob?.isActive == true) error("自动回复任务已在运行")
        val account = ConfigStore.parseAccount(root.optJSONObject("account"))
        val config = ConfigStore.parseAutoReply(root.getJSONObject("auto_reply"), account)
        autoReplyCancel.set(false)
        autoReplyJob = scope.launch {
            val sent = runAutoReply(config, { EventBus.log("auto_reply", it) }) {
                autoReplyCancel.get()
            }
            EventBus.taskStopped("auto_reply", sent)
        }
        "OK"
    } catch (e: Exception) {
        "ERROR:${e.message}"
    }

    fun stopAutoReply() {
        autoReplyCancel.set(true)
    }

    fun startPrivateMessage(root: JSONObject): String = try {
        if (privateMessageJob?.isActive == true) error("私信任务已在运行")
        val account = ConfigStore.parseAccount(root.optJSONObject("account"))
        val config = ConfigStore.parsePrivateMessage(root.getJSONObject("private_message"), account)
        privateMessageCancel.set(false)
        privateMessageJob = scope.launch {
            val sent = runPrivateMessage(config, { EventBus.log("pm", it) }) {
                privateMessageCancel.get()
            }
            EventBus.taskStopped("pm", sent)
        }
        "OK"
    } catch (e: Exception) {
        "ERROR:${e.message}"
    }

    fun stopPrivateMessage() {
        privateMessageCancel.set(true)
    }

    fun startPmAutoReply(root: JSONObject): String = try {
        if (pmAutoReplyJob?.isActive == true) error("私信监听任务已在运行")
        val account = ConfigStore.parseAccount(root.optJSONObject("account"))
        val config = ConfigStore.parsePmAutoReply(root.getJSONObject("pm_auto_reply"), account)
        pmAutoReplyCancel.set(false)
        pmAutoReplyJob = scope.launch {
            val sent = runPmAutoReply(config, { EventBus.log("pm_ar", it) }) {
                pmAutoReplyCancel.get()
            }
            EventBus.taskStopped("pm_ar", sent)
        }
        "OK"
    } catch (e: Exception) {
        "ERROR:${e.message}"
    }

    fun stopPmAutoReply() {
        pmAutoReplyCancel.set(true)
    }

    fun stopAll() {
        autoReplyCancel.set(true)
        privateMessageCancel.set(true)
        pmAutoReplyCancel.set(true)
    }
}
