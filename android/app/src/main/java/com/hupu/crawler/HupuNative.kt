package com.hupu.crawler

object HupuNative {
    init {
        System.loadLibrary("hupu_ffi")
    }

    external fun coreVersion(): String
    external fun validateCookie(cookie: String): String
    external fun parseLoginPuid(cookie: String): String
    external fun loadConfigJson(path: String): String
    external fun saveConfigJson(path: String, json: String): String
    external fun startPmAutoReply(configJson: String): String
    external fun stopPmAutoReply()
    external fun startInboxAutoReply(configJson: String): String
    external fun stopInboxAutoReply()
    external fun startAutoReply(configJson: String): String
    external fun stopAutoReply()
    external fun pollEvents(): String
    external fun taskStatusJson(): String
    external fun stopAll()

    fun isError(result: String): Boolean = result.startsWith("ERROR:")
    fun errorMessage(result: String): String = result.removePrefix("ERROR:")
}
