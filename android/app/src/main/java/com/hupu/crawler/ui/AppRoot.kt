package com.hupu.crawler.ui

import androidx.compose.runtime.Composable
import androidx.lifecycle.viewmodel.compose.viewModel

@Composable
fun AppRoot(vm: MainViewModel = viewModel()) {
    if (vm.showMain.value) {
        MainScreen(vm)
    } else {
        AccountScreen(vm)
    }
}
