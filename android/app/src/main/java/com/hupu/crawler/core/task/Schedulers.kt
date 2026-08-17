package com.hupu.crawler.core.task

import com.hupu.crawler.core.api.PmInboxApi
import com.hupu.crawler.core.api.PrivateMessageApi
import com.hupu.crawler.core.api.ReplyApi
import com.hupu.crawler.core.client.HupuClient
import com.hupu.crawler.core.model.AutoReplyConfig
import com.hupu.crawler.core.model.PmAutoReplyConfig
import com.hupu.crawler.core.model.PrivateMessageConfig
import com.hupu.crawler.core.model.PrivateMessageSendError
import com.hupu.crawler.core.model.PrivateMessageTarget
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlin.coroutines.coroutineContext

internal suspend fun waitSeconds(secs: Long, cancelled: () -> Boolean): Boolean {
    repeat(secs.toInt()) {
        if (cancelled() || !coroutineContext.isActive) return false
        delay(1000)
    }
    return !cancelled() && coroutineContext.isActive
}

internal fun nextMessage(messages: List<String>, rotate: Boolean, index: Int): Pair<String, Int> {
    if (messages.isEmpty()) return "" to index
    return if (rotate) {
        val content = messages[index % messages.size]
        content to (index + 1)
    } else {
        messages[0] to index
    }
}

internal suspend fun runAutoReply(
    config: AutoReplyConfig,
    log: (String) -> Unit,
    cancelled: () -> Boolean,
): Int {
    log("任务已启动")
    val client = HupuClient.withCookie(config.cookie)
    val meta = ReplyApi.fetchThreadMeta(client, config.threadUrl)
    log("帖子: ${meta.title} | tid=${meta.tid} fid=${meta.fid} topicId=${meta.topicId}")

    if (config.messages.isEmpty()) {
        log("错误: 回复内容列表为空")
        return 0
    }

    var sent = 0
    var msgIndex = 0

    while (!cancelled()) {
        if (config.maxCount > 0 && sent >= config.maxCount) {
            log("已完成，共发送 $sent 条")
            return sent
        }

        val (content, newIndex) = nextMessage(config.messages, config.rotateMessages, msgIndex)
        msgIndex = newIndex
        log("正在发送第 ${sent + 1} 条回复…")

        try {
            val result = ReplyApi.createReply(client, meta, config.targetPid, content)
            sent++
            log("发送成功 pid=${result.pid}，累计 $sent 条: ${result.message}")
        } catch (e: Exception) {
            log("发送失败: ${e.message}")
            if (config.stopOnError) return sent
        }

        if (config.maxCount > 0 && sent >= config.maxCount) {
            log("已完成，共发送 $sent 条")
            return sent
        }
        if (cancelled()) break

        log("等待 ${config.intervalSecs} 秒…")
        if (!waitSeconds(config.intervalSecs, cancelled)) break
    }
    return sent
}

internal suspend fun runPrivateMessage(
    config: PrivateMessageConfig,
    log: (String) -> Unit,
    cancelled: () -> Boolean,
): Int {
    log("任务已启动")
    val client = HupuClient.withCookie(config.cookie)
    val target = PrivateMessageApi.resolveTarget(client, config.targetUser)
    val nick = target.nickname ?: target.puid
    log("目标用户: $nick (puid=${target.puid})")

    if (config.messages.isEmpty()) {
        log("错误: 私信内容列表为空")
        return 0
    }

    var sent = 0
    var msgIndex = 0

    while (!cancelled()) {
        if (config.maxCount > 0 && sent >= config.maxCount) {
            log("已完成，共发送 $sent 条")
            return sent
        }

        val (content, newIndex) = nextMessage(config.messages, config.rotateMessages, msgIndex)
        msgIndex = newIndex
        log("正在发送第 ${sent + 1} 条私信…")

        try {
            val result = PrivateMessageApi.sendPrivateMessage(client, target, content, config.deviceId)
            sent++
            log("发送成功 msgId=${result.msgId}，累计 $sent 条: ${result.message}")
        } catch (e: PrivateMessageSendError.Duplicate) {
            log("跳过重复: ${e.message}")
        } catch (e: PrivateMessageSendError.Other) {
            log("发送失败: ${e.message}")
            if (config.stopOnError) return sent
        } catch (e: Exception) {
            log("发送失败: ${e.message}")
            if (config.stopOnError) return sent
        }

        if (config.maxCount > 0 && sent >= config.maxCount) {
            log("已完成，共发送 $sent 条")
            return sent
        }
        if (cancelled()) break

        log("等待 ${config.intervalSecs} 秒…")
        if (!waitSeconds(config.intervalSecs, cancelled)) break
    }
    return sent
}

internal suspend fun runPmAutoReply(
    config: PmAutoReplyConfig,
    log: (String) -> Unit,
    cancelled: () -> Boolean,
): Int {
    log("任务已启动")
    val client = HupuClient.withCookie(config.cookie)

    if (config.messages.isEmpty()) {
        log("错误: 回复内容列表为空")
        return 0
    }
    if (config.targetPuids.isEmpty()) {
        log("错误: 请填写至少一个监听 PUID")
        return 0
    }

    val seenIds = mutableSetOf<String>()
    var sent = 0
    var msgIndex = 0
    var seeded = false

    while (!cancelled()) {
        var newCount = 0

        for (targetPuid in config.targetPuids) {
            if (cancelled()) break
            try {
                val messages = PmInboxApi.fetchIncomingPmMessages(client, targetPuid)
                for (msg in messages) {
                    if (seenIds.contains(msg.msgId)) continue
                    newCount++
                    seenIds.add(msg.msgId)

                    if (config.skipExistingOnStart && !seeded) continue

                    log("新私信 ${msg.fromNickname}@${msg.fromPuid}: ${msg.content}")

                    val (replyBase, newIndex) = nextMessage(config.messages, config.rotateMessages, msgIndex)
                    msgIndex = newIndex

                    val target = PrivateMessageTarget(
                        puid = targetPuid,
                        nickname = msg.fromNickname.takeIf { it.isNotEmpty() },
                    )
                    try {
                        val result = PrivateMessageApi.sendPrivateMessage(
                            client, target, replyBase, config.deviceId,
                        )
                        sent++
                        log("已回复 $targetPuid msgId=${result.msgId}，累计 $sent 条")
                    } catch (e: PrivateMessageSendError.Duplicate) {
                        log("跳过重复回复")
                    } catch (e: PrivateMessageSendError.Other) {
                        log("回复 $targetPuid 失败: ${e.message}")
                        if (config.stopOnError) return sent
                    }
                }
            } catch (e: Exception) {
                log("拉取 $targetPuid 私信: ${e.message}")
                if (config.stopOnError) return sent
            }
        }

        if (config.skipExistingOnStart && !seeded) {
            seeded = true
            if (newCount > 0) log("启动时已记录 $newCount 条现有私信，不自动回复")
        }

        if (cancelled()) break

        val waitSecs = config.pollIntervalSecs.coerceAtLeast(3)
        log("轮询完成，等待 ${waitSecs} 秒…")
        if (!waitSeconds(waitSecs, cancelled)) break
    }
    return sent
}
