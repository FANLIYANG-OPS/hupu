package com.hupu.crawler.core.util

object CookieUtils {
    fun validate(cookie: String) {
        val trimmed = cookie.trim()
        require(trimmed.isNotEmpty()) { "Cookie 不能为空" }
        require(trimmed.contains("u=") || trimmed.contains("_HUPUSSOID=")) {
            "Cookie 中缺少登录字段，请确认已在浏览器登录虎扑"
        }
    }

    fun summary(cookie: String): String {
        val count = cookie.split(';').count { it.contains('=') }
        val loggedIn = cookie.contains("u=") || cookie.contains("_HUPUSSOID=")
        return "$count 个字段，登录状态: ${if (loggedIn) "已登录" else "未登录"}"
    }

    fun extractValue(cookie: String, name: String): String? {
        for (part in cookie.split(';')) {
            val trimmed = part.trim()
            if (trimmed.startsWith("$name=")) {
                return trimmed.removePrefix("$name=")
            }
        }
        return null
    }

    fun parseLoginPuid(cookie: String): String? {
        val u = extractValue(cookie, "u") ?: return null
        val part = u.split('|').getOrNull(1)?.takeIf { it.isNotEmpty() }
        return part
    }
}
