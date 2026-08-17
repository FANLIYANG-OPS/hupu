package com.hupu.crawler

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import com.hupu.crawler.ui.AppRoot
import com.hupu.crawler.ui.HupuTheme

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent {
            HupuTheme {
                AppRoot()
            }
        }
    }
}
