package com.hupu.crawler.core.persistence

import org.json.JSONObject

/** 与桌面端一致的 JSON 导入导出。 */
object ConfigManager {
    fun parseImport(json: String): JSONObject {
        val trimmed = json.trim()
        require(trimmed.isNotEmpty()) { "配置不能为空" }
        return ConfigStore.migrateRoot(JSONObject(trimmed))
    }

    fun exportPretty(root: JSONObject): String = root.toString(2)
}
