package com.hupu.crawler.ui

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

private val HupuGreen = Color(0xFF2E7D32)

@Composable
fun HupuTheme(content: @Composable () -> Unit) {
    val dark = isSystemInDarkTheme()
    val colors = if (dark) {
        darkColorScheme(primary = HupuGreen)
    } else {
        lightColorScheme(primary = HupuGreen)
    }
    MaterialTheme(colorScheme = colors, content = content)
}
