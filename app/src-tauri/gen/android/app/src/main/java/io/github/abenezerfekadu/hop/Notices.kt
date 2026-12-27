package io.github.abenezerfekadu.hop

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat

/** Everything Hop puts in the notification shade. */
object Notices {
  const val STATUS = 1
  private const val ATTENTION = 2
  private const val QUIET = "status"
  private const val LOUD = "attention"

  private fun manager(c: Context) = c.getSystemService(NotificationManager::class.java)

  private fun channels(c: Context) {
    manager(c).createNotificationChannel(
      NotificationChannel(QUIET, "Running transfers", NotificationManager.IMPORTANCE_LOW)
    )
    manager(c).createNotificationChannel(
      NotificationChannel(LOUD, "Requests and results", NotificationManager.IMPORTANCE_HIGH)
    )
  }

  private fun base(c: Context, channel: String, title: String, text: String): NotificationCompat.Builder {
    channels(c)
    val open = Intent(c, MainActivity::class.java)
      .setAction(Intent.ACTION_MAIN)
      .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
    return NotificationCompat.Builder(c, channel)
      .setSmallIcon(R.drawable.ic_notification)
      .setColor(0xFF14734A.toInt())
      .setContentTitle(title)
      .setContentText(text)
      .setContentIntent(PendingIntent.getActivity(c, 0, open, PendingIntent.FLAG_IMMUTABLE))
  }

  fun status(
    c: Context, title: String, text: String, percent: Int, busy: Boolean, paused: Boolean,
  ): Notification {
    val b = base(c, QUIET, title, text).setOngoing(true).setOnlyAlertOnce(true).setShowWhen(false)
      // Android otherwise holds the notification back for ten seconds.
      .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
    if (busy) {
      b.setCategory(NotificationCompat.CATEGORY_PROGRESS)
      if (percent >= 0) b.setProgress(100, percent, false).setSubText("$percent%")
      if (paused) b.addAction(action(c, "resume", "Continue")) else b.addAction(action(c, "pause", "Pause"))
      b.addAction(action(c, "cancel", "Cancel"))
    }
    return b.build()
  }

  private fun action(c: Context, name: String, label: String) = NotificationCompat.Action(
    0, label,
    PendingIntent.getBroadcast(
      c, 0, Intent(c, ActionReceiver::class.java).setAction(name), PendingIntent.FLAG_IMMUTABLE
    ),
  )

  fun allowed(c: Context) =
    android.os.Build.VERSION.SDK_INT < 33 ||
      ContextCompat.checkSelfPermission(c, Manifest.permission.POST_NOTIFICATIONS) ==
      PackageManager.PERMISSION_GRANTED

  fun attention(c: Context, title: String, text: String) {
    if (allowed(c)) {
      manager(c).notify(ATTENTION, base(c, LOUD, title, text).setAutoCancel(true).build())
    }
  }

  fun clearAttention(c: Context) = manager(c).cancel(ATTENTION)
}

/** Passes a press on the notification's buttons on to the engine. */
class ActionReceiver : BroadcastReceiver() {
  override fun onReceive(c: Context, intent: Intent) {
    handler?.invoke(intent.action ?: return)
  }

  companion object {
    var handler: ((String) -> Unit)? = null
  }
}
