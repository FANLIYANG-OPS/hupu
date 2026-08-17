package com.hupu.crawler.ui

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

private val LightColors = lightColorScheme(
    primary = AppColors.Primary,
    onPrimary = Color.White,
    primaryContainer = AppColors.Primary.copy(alpha = 0.12f),
    secondary = AppColors.Secondary,
    onSecondary = Color.White,
    background = Color.White,
    surface = Color.White,
    surfaceVariant = AppColors.SurfaceVariant,
    error = AppColors.StatusError,
)

@Composable
fun HupuTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = LightColors,
        content = content,
    )
}
