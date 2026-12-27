package io.github.abenezerfekadu.hop

import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.wifi.WifiManager
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import android.util.Log

/**
 * Keeps the process alive while something is moving, or while the user wants
 * Hop to stay reachable. The engine itself runs in Rust, not here.
 */
class TransferService : Service() {
  private lateinit var cpu: PowerManager.WakeLock
  private lateinit var wifi: WifiManager.WifiLock
  private lateinit var multicast: WifiManager.MulticastLock

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onCreate() {
    super.onCreate()
    val manager = applicationContext.getSystemService(WifiManager::class.java)
    cpu = getSystemService(PowerManager::class.java)
      .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "hop:transfer")
    @Suppress("DEPRECATION") // The replacement only works with the screen on.
    wifi = manager.createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "hop:transfer")
    multicast = manager.createMulticastLock("hop:background")
    cpu.setReferenceCounted(false)
    wifi.setReferenceCounted(false)
    multicast.setReferenceCounted(false)
    multicast.acquire()
  }

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    val notice = Notices.status(
      this,
      intent?.getStringExtra("title") ?: "Hop",
      intent?.getStringExtra("text") ?: "",
      intent?.getIntExtra("percent", -1) ?: -1,
      intent?.getBooleanExtra("busy", false) == true,
      intent?.getBooleanExtra("paused", false) == true,
    )
    if (Build.VERSION.SDK_INT >= 29) {
      startForeground(Notices.STATUS, notice, ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE)
    } else {
      startForeground(Notices.STATUS, notice)
    }
    if (intent?.getBooleanExtra("busy", false) == true) {
      // Renewed by every progress update; the limit covers an update that never comes.
      cpu.acquire(60_000)
      wifi.acquire()
    } else {
      cpu.release()
      wifi.release()
    }
    return START_NOT_STICKY
  }

  override fun onDestroy() {
    cpu.release()
    wifi.release()
    multicast.release()
    super.onDestroy()
  }

  companion object {
    fun update(
      c: Context, keep: Boolean, busy: Boolean, paused: Boolean, title: String, text: String, percent: Int,
    ) {
      val intent = Intent(c, TransferService::class.java)
      if (!keep) {
        c.stopService(intent)
        return
      }
      intent.putExtra("busy", busy).putExtra("paused", paused)
        .putExtra("title", title).putExtra("text", text).putExtra("percent", percent)
      try {
        c.startForegroundService(intent)
      } catch (e: IllegalStateException) {
        // Android refuses new services from the background. The transfer still
        // runs until the system pauses the app, and resumes when it returns.
        Log.w("Hop", "service not started", e)
      }
    }
  }
}
