package com.hupu.crawler.ui

import androidx.compose.foundation.background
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
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationBarItemDefaults
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun MainScreen(vm: MainViewModel) {
    val tab by vm.selectedTab

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text("虎扑工具") },
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = MaterialTheme.colorScheme.primary,
                    titleContentColor = MaterialTheme.colorScheme.onPrimary,
                    actionIconContentColor = MaterialTheme.colorScheme.onPrimary,
                ),
                actions = {
                    TextButton(onClick = { vm.saveConfig() }) {
                        Text("保存", color = MaterialTheme.colorScheme.onPrimary)
                    }
                    TextButton(onClick = { vm.stopAll() }) {
                        Text("全停", color = MaterialTheme.colorScheme.onPrimary)
                    }
                    TextButton(onClick = { vm.logoutAccount() }) {
                        Text("账号", color = MaterialTheme.colorScheme.onPrimary)
                    }
                },
            )
        },
        bottomBar = {
            NavigationBar {
                FeatureTab.entries.forEach { item ->
                    NavigationBarItem(
                        selected = tab == item,
                        onClick = { vm.selectedTab.value = item },
                        icon = { Icon(item.icon, contentDescription = item.title) },
                        label = { Text(item.title) },
                        colors = NavigationBarItemDefaults.colors(
                            selectedIconColor = MaterialTheme.colorScheme.primary,
                            selectedTextColor = MaterialTheme.colorScheme.primary,
                            indicatorColor = MaterialTheme.colorScheme.primaryContainer,
                        ),
                    )
                }
            }
        },
    ) { padding ->
        Column(
            modifier = Modifier
                .padding(padding)
                .fillMaxSize()
                .padding(horizontal = 16.dp),
        ) {
            Text(
                tab.title,
                style = MaterialTheme.typography.titleMedium,
                modifier = Modifier.padding(vertical = 12.dp),
            )

            Column(
                modifier = Modifier
                    .weight(1f)
                    .verticalScroll(rememberScrollState()),
            ) {
                when (tab) {
                    FeatureTab.AutoReply -> AutoReplyForm(vm)
                    FeatureTab.PrivateMessage -> PrivateMessageForm(vm)
                    FeatureTab.PmAutoReply -> PmAutoReplyForm(vm)
                }

                Spacer(Modifier.height(12.dp))

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Button(onClick = { vm.startCurrentTask() }, modifier = Modifier.weight(1f)) {
                        Text("启动")
                    }
                    OutlinedButton(onClick = { vm.stopCurrentTask() }, modifier = Modifier.weight(1f)) {
                        Text("停止")
                    }
                }

                if (vm.statusMessage.value.isNotBlank()) {
                    Text(
                        vm.statusMessage.value,
                        style = MaterialTheme.typography.bodySmall,
                        modifier = Modifier.padding(top = 8.dp),
                    )
                }

                LogPanel(title = tab.title, lines = vm.logsFor(tab), onClear = { vm.clearLogs(tab) })
            }
        }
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
    Field("私信内容（每行一条）", vm.pmMessages, minLines = 4)
    Field("间隔（秒）", vm.pmInterval)
}

@Composable
private fun PmAutoReplyForm(vm: MainViewModel) {
    Field("自动回复内容", vm.pmArMessages, minLines = 4)
    Field("轮询间隔（秒）", vm.pmArPollSecs)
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
        modifier = Modifier.fillMaxWidth().padding(vertical = 4.dp),
        minLines = minLines,
    )
}

@Composable
private fun LogPanel(title: String, lines: List<String>, onClear: () -> Unit) {
    Spacer(Modifier.height(16.dp))
    Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
        Text("运行日志 · $title", style = MaterialTheme.typography.titleSmall)
        TextButton(onClick = onClear) { Text("清空") }
    }
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .height(160.dp)
            .background(MaterialTheme.colorScheme.surfaceVariant)
            .verticalScroll(rememberScrollState())
            .padding(12.dp),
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
