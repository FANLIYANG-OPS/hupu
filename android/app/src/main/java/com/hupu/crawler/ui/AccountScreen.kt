package com.hupu.crawler.ui

import android.content.Intent
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AccountScreen(vm: MainViewModel) {
    var showImportDialog by remember { mutableStateOf(false) }
    var importJsonText by remember { mutableStateOf("") }

    Scaffold(
        topBar = { TopAppBar(title = { Text("账号配置") }) },
        bottomBar = {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Button(
                    onClick = { vm.useDefaultConfigAndEnter() },
                    modifier = Modifier.fillMaxWidth(),
                ) { Text("使用默认配置进入") }
                OutlinedButton(
                    onClick = { vm.confirmAccountAndEnter() },
                    enabled = vm.cookie.value.trim().isNotEmpty(),
                    modifier = Modifier.fillMaxWidth(),
                ) { Text("进入应用") }
            }
        },
    ) { padding ->
        Column(
            modifier = Modifier
                .padding(padding)
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 16.dp, vertical = 12.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Text(
                "Cookie、deviceId、目标 PUID 在此统一配置，各功能页不再重复填写。",
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )

            vm.crashLogText.value?.let { crash ->
                CrashLogBanner(text = crash, onClear = { vm.clearCrashLog() })
            }

            FlatSection("Cookie") {
                OutlinedTextField(
                    value = vm.cookie.value,
                    onValueChange = { vm.cookie.value = it },
                    label = { Text("Cookie") },
                    modifier = Modifier.fillMaxWidth(),
                    minLines = 4,
                    textStyle = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace),
                )
            }

            FlatSection("deviceId") {
                OutlinedTextField(
                    value = vm.deviceId.value,
                    onValueChange = { vm.deviceId.value = it },
                    label = { Text("deviceId") },
                    modifier = Modifier.fillMaxWidth(),
                    minLines = 2,
                    textStyle = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace),
                )
            }

            FlatSection("目标 PUID") {
                OutlinedTextField(
                    value = vm.targetPuids.value,
                    onValueChange = { vm.targetPuids.value = it },
                    label = { Text("每行一个，私信/监听共用") },
                    modifier = Modifier.fillMaxWidth(),
                    minLines = 2,
                )
            }

            FlatSection("配置 JSON") {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Button(onClick = { showImportDialog = true }, modifier = Modifier.weight(1f)) {
                        Text("导入")
                    }
                    OutlinedButton(
                        onClick = {
                            importJsonText = vm.exportConfigJson()
                            showImportDialog = true
                        },
                        modifier = Modifier.weight(1f),
                    ) { Text("导出") }
                }
            }

            if (vm.statusMessage.value.isNotBlank()) {
                Text(
                    vm.statusMessage.value,
                    color = if (vm.cookieOk.value) AppColors.StatusOk else AppColors.StatusError,
                    modifier = Modifier.padding(top = 8.dp),
                )
            }
        }
    }

    if (showImportDialog) {
        ConfigJsonDialog(
            text = importJsonText,
            onTextChange = { importJsonText = it },
            onDismiss = { showImportDialog = false },
            onImport = {
                vm.importConfigJson(importJsonText)
                showImportDialog = false
            },
            onCopy = { vm.copyToClipboard(importJsonText) },
        )
    }
}

@Composable
fun FlatSection(title: String, content: @Composable () -> Unit) {
    Column(modifier = Modifier.fillMaxWidth()) {
        Text(
            title,
            style = MaterialTheme.typography.titleMedium,
            color = MaterialTheme.colorScheme.primary,
            modifier = Modifier.padding(bottom = 8.dp, top = 8.dp),
        )
        content()
        HorizontalDivider(modifier = Modifier.padding(top = 12.dp))
    }
}

@Composable
private fun ConfigJsonDialog(
    text: String,
    onTextChange: (String) -> Unit,
    onDismiss: () -> Unit,
    onImport: () -> Unit,
    onCopy: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("配置 JSON") },
        text = {
            OutlinedTextField(
                value = text,
                onValueChange = onTextChange,
                modifier = Modifier.fillMaxWidth().height(280.dp),
                minLines = 12,
                textStyle = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace),
            )
        },
        confirmButton = { TextButton(onClick = onImport) { Text("导入") } },
        dismissButton = {
            Row {
                TextButton(onClick = onCopy) { Text("复制") }
                TextButton(onClick = onDismiss) { Text("关闭") }
            }
        },
    )
}

@Composable
fun CrashLogBanner(text: String, onClear: () -> Unit) {
    val context = LocalContext.current
    Column(modifier = Modifier.fillMaxWidth().padding(vertical = 8.dp)) {
        Text("上次崩溃日志", style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.error)
        Column(
            modifier = Modifier.fillMaxWidth().height(80.dp).verticalScroll(rememberScrollState()),
        ) {
            Text(text, fontFamily = FontFamily.Monospace, style = MaterialTheme.typography.bodySmall)
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            TextButton(onClick = {
                context.startActivity(
                    Intent.createChooser(
                        Intent(Intent.ACTION_SEND).apply {
                            type = "text/plain"
                            putExtra(Intent.EXTRA_TEXT, text)
                        },
                        "分享崩溃日志",
                    ),
                )
            }) { Text("分享") }
            TextButton(onClick = onClear) { Text("清除") }
        }
    }
}
