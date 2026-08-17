package com.hupu.crawler.ui

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Reply
import androidx.compose.material.icons.filled.Email
import androidx.compose.material.icons.filled.Notifications

enum class FeatureTab(
    val title: String,
    val panel: String,
    val desktopSideTab: String,
    val icon: ImageVector,
) {
    AutoReply("自动回复", "auto_reply", "auto_reply", Icons.AutoMirrored.Filled.Reply),
    PrivateMessage("私信", "pm", "private_message", Icons.Default.Email),
    PmAutoReply("私信监听", "pm_ar", "pm_auto_reply", Icons.Default.Notifications),
    ;

    companion object {
        fun fromDesktopSideTab(value: String): FeatureTab? {
            if (value.isBlank()) return null
            return when (value) {
                "inbox_auto_reply" -> PmAutoReply
                else -> entries.firstOrNull { it.desktopSideTab == value || it.panel == value }
            }
        }
    }
}

object AppColors {
    val Primary = Color(0xFF0089FF)
    val PrimaryDark = Color(0xFF0066CC)
    val Secondary = Color(0xFFFF6B35)
    val StatusOk = Color(0xFF2E7D32)
    val StatusError = Color(0xFFC62828)
    val SurfaceVariant = Color(0xFFF5F5F5)
}
