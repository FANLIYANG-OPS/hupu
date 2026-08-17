package com.hupu.crawler.core.model

data class AccountConfig(
    val cookie: String = "",
    val deviceId: String = "",
    val targetPuids: List<String> = emptyList(),
)

data class AutoReplyConfig(
    val cookie: String,
    val threadUrl: String,
    val targetPid: String,
    val messages: List<String>,
    val intervalSecs: Long = 60,
    val maxCount: Int = 0,
    val rotateMessages: Boolean = true,
    val stopOnError: Boolean = false,
)

data class PrivateMessageConfig(
    val cookie: String,
    val targetUser: String,
    val deviceId: String,
    val messages: List<String>,
    val intervalSecs: Long = 120,
    val maxCount: Int = 0,
    val rotateMessages: Boolean = true,
    val stopOnError: Boolean = false,
)

data class PmAutoReplyConfig(
    val cookie: String,
    val deviceId: String,
    val messages: List<String>,
    val pollIntervalSecs: Long = 5,
    val rotateMessages: Boolean = true,
    val stopOnError: Boolean = false,
    val skipExistingOnStart: Boolean = true,
    val targetPuids: List<String>,
)

data class ThreadMeta(
    val tid: String,
    val fid: Int,
    val topicId: Int,
    val title: String,
)

data class ReplyResult(val pid: String, val message: String)

data class PrivateMessageTarget(
    val puid: String,
    val euid: String? = null,
    val nickname: String? = null,
)

data class PrivateMessageResult(val message: String, val msgId: String)

sealed class PrivateMessageSendError : Exception() {
    data object Duplicate : PrivateMessageSendError() {
        private fun readResolve(): Any = Duplicate
        override val message: String =
            "重复发送：与近期已发内容相同。接口与 Cookie 正常，请更换文案或稍后再试"
    }

    data class Other(override val message: String) : PrivateMessageSendError()
}

data class PmMessage(
    val msgId: String,
    val fromPuid: String,
    val fromNickname: String,
    val content: String,
    val isSelf: Boolean,
)
