package com.hupu.crawler.service

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import com.hupu.crawler.MainActivity
import com.hupu.crawler.R
import com.hupu.crawler.core.task.TaskManager
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject

/// 前台服务：保持后台任务在 Android 6+ 上持续运行。
class HupuForegroundService : Service() {
    private val scope = CoroutineScope(Dispatchers.Default)
    private var statusJob: Job? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        createChannel()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_STOP -> {
                TaskManager.stopAll()
                stopSelf()
                return START_NOT_STICKY
            }
        }

        startForeground(NOTIFICATION_ID, buildNotification("虎扑工具运行中"))
        startStatusWatcher()
        return START_STICKY
    }

    override fun onDestroy() {
        statusJob?.cancel()
        TaskManager.stopAll()
        super.onDestroy()
    }

    private fun startStatusWatcher() {
        statusJob?.cancel()
        statusJob = scope.launch {
            while (isActive) {
                val running = TaskManager.isAnyRunning()
                updateNotification(if (running) "后台任务运行中" else "等待任务")
                delay(if (running) 500 else 2000)
            }
        }
    }

    private fun updateNotification(text: String) {
        val manager = getSystemService(NotificationManager::class.java)
        manager.notify(NOTIFICATION_ID, buildNotification(text))
    }

    private fun buildNotification(text: String): Notification {
        val launchIntent = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setContentTitle("虎扑工具")
            .setContentText(text)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentIntent(launchIntent)
            .setOngoing(true)
            .build()
    }

    private fun createChannel() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val channel = NotificationChannel(
                CHANNEL_ID,
                "虎扑后台任务",
                NotificationManager.IMPORTANCE_LOW,
            )
            getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
        }
    }

    companion object {
        const val ACTION_STOP = "com.hupu.crawler.STOP"
        private const val CHANNEL_ID = "hupu_tasks"
        private const val NOTIFICATION_ID = 1001

        fun start(context: Context) {
            val intent = Intent(context, HupuForegroundService::class.java)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                context.startForegroundService(intent)
            } else {
                context.startService(intent)
            }
        }

        fun stop(context: Context) {
            val intent = Intent(context, HupuForegroundService::class.java).apply {
                action = ACTION_STOP
            }
            context.startService(intent)
        }
    }
}

/// 事件总线，Compose UI 订阅任务日志。
object EventBus {
    private val listeners = mutableSetOf<(String) -> Unit>()

    fun subscribe(listener: (String) -> Unit) {
        listeners.add(listener)
    }

    fun unsubscribe(listener: (String) -> Unit) {
        listeners.remove(listener)
    }

    fun log(panel: String, message: String) {
        val arr = JSONArray()
        arr.put(
            JSONObject()
                .put("kind", "log")
                .put("panel", panel)
                .put("message", message),
        )
        emit(arr.toString())
    }

    fun taskStopped(panel: String, sent: Int) {
        val arr = JSONArray()
        arr.put(
            JSONObject()
                .put("kind", "task_stopped")
                .put("panel", panel)
                .put("sent", sent),
        )
        emit(arr.toString())
    }

    private fun emit(json: String) {
        listeners.forEach { it(json) }
    }
}
