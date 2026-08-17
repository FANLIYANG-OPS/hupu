package com.hupu.crawler.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Tab
import androidx.compose.material3.TabRow
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.lifecycle.viewmodel.compose.viewModel

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun MainScreen(vm: MainViewModel = viewModel()) {
    val tab by vm.selectedTab
    val cookieOk by vm.cookieOk

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text("虎扑工具 ${HupuNativeLabel()}") },
                actions = {
                    TextButton(onClick = { vm.saveConfig() }) { Text("保存") }
                    TextButton(onClick = { vm.stopAll() }) { Text("全停") }
                },
            )
        },
    ) { padding ->
        Column(
            modifier = Modifier
                .padding(padding)
                .fillMaxSize()
                .padding(12.dp),
        ) {
            if (!cookieOk) {
                CookieSection(vm)
                Spacer(Modifier.height(12.dp))
            } else {
                Text(
                    "Cookie: ${vm.cookieSummary.value}",
                    style = MaterialTheme.typography.bodySmall,
                )
                TextButton(onClick = { vm.cookieOk.value = false }) { Text("更换 Cookie") }
            }

            TabRow(selectedTabIndex = tab.ordinal) {
                FeatureTab.entries.forEach { item ->
                    Tab(
                        selected = tab == item,
                        onClick = { vm.selectedTab.value = item },
                        text = { Text(item.title) },
                    )
                }
            }

            Spacer(Modifier.height(8.dp))

            Column(
                modifier = Modifier
                    .weight(1f)
                    .verticalScroll(rememberScrollState()),
            ) {
                when (tab) {
                    FeatureTab.AutoReply -> AutoReplyForm(vm)
                    FeatureTab.PrivateMessage -> PrivateMessageForm(vm)
                    FeatureTab.PmAutoReply -> PmAutoReplyForm(vm)
                    FeatureTab.InboxAutoReply -> InboxAutoReplyForm(vm)
                }
            }

            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(
                    onClick = { vm.startCurrentTask() },
                    enabled = cookieOk && tab != FeatureTab.PrivateMessage,
                    modifier = Modifier.weight(1f),
                ) { Text("启动") }
                Button(
                    onClick = { vm.stopCurrentTask() },
                    modifier = Modifier.weight(1f),
                ) { Text("停止") }
            }

            if (vm.statusMessage.value.isNotBlank()) {
                Text(vm.statusMessage.value, style = MaterialTheme.typography.bodySmall)
            }

            LogPanel(
                title = tab.title,
                lines = vm.logsFor(tab),
                onClear = { vm.clearLogs(tab) },
            )
        }
    }
}

@Composable
private fun HupuNativeLabel(): String = try {
    "v${com.hupu.crawler.HupuNative.coreVersion()}"
} catch (_: UnsatisfiedLinkError) {
    "(native 未加载)"
}

@Composable
private fun CookieSection(vm: MainViewModel) {
    OutlinedTextField(
        value = vm.cookie.value,
        onValueChange = { vm.cookie.value = it },
        label = { Text("Cookie") },
        modifier = Modifier.fillMaxWidth(),
        minLines = 3,
    )
    Button(onClick = { vm.confirmCookie() }, modifier = Modifier.fillMaxWidth()) {
        Text("确认 Cookie")
    }
}

@Composable
private fun AutoReplyForm(vm: MainViewModel) {
    Field("帖子 URL", vm.replyThreadUrl)
    Field("目标 pid", vm.replyTargetPid)
    Field("回复内容（每行一条）", vm.replyMessages, minLines = 4)
    Field("间隔（秒）", vm.replyInterval)
}

@Composable
private fun PrivateMessageForm(vm: MainViewModel) {
    Text("私信定时发送在 Android 首版暂未接入，配置可保存并与桌面端共用。")
    Field("目标用户", vm.pmTarget)
    Field("deviceId", vm.pmDeviceId)
    Field("私信内容", vm.pmMessages, minLines = 4)
}

@Composable
private fun PmAutoReplyForm(vm: MainViewModel) {
    Field("监听 PUID（每行一个）", vm.pmArTargets, minLines = 2)
    Field("deviceId", vm.pmArDeviceId)
    Field("自动回复内容", vm.pmArMessages, minLines = 4)
    Field("轮询间隔（秒）", vm.pmArPollSecs)
}

@Composable
private fun InboxAutoReplyForm(vm: MainViewModel) {
    Field("目标 PUID（每行一个）", vm.inboxTargets, minLines = 2)
    Field("自动回复内容", vm.inboxMessages, minLines = 4)
    Field("轮询间隔（秒）", vm.inboxPollSecs)
}

@Composable
private fun Field(
    label: String,
    state: androidx.compose.runtime.MutableState<String>,
    minLines: Int = 1,
) {
    OutlinedTextField(
        value = state.value,
        onValueChange = { state.value = it },
        label = { Text(label) },
        modifier = Modifier
            .fillMaxWidth()
            .padding(vertical = 4.dp),
        minLines = minLines,
    )
}

@Composable
private fun LogPanel(title: String, lines: List<String>, onClear: () -> Unit) {
    Spacer(Modifier.height(8.dp))
    Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
        Text("运行日志 · $title", style = MaterialTheme.typography.titleSmall)
        TextButton(onClick = onClear) { Text("清空") }
    }
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .height(160.dp)
            .verticalScroll(rememberScrollState()),
    ) {
        if (lines.isEmpty()) {
            Text("暂无日志", fontFamily = FontFamily.Monospace, style = MaterialTheme.typography.bodySmall)
        } else {
            lines.forEach { line ->
                Text(line, fontFamily = FontFamily.Monospace, style = MaterialTheme.typography.bodySmall)
            }
        }
    }
}
