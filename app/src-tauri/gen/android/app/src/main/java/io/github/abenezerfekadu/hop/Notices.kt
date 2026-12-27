package io.github.abenezerfekadu.hop

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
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

  fun status(c: Context, title: String, text: String, percent: Int): Notification {
    val b = base(c, QUIET, title, text).setOngoing(true).setOnlyAlertOnce(true)
    if (percent >= 0) b.setProgress(100, percent, false)
    return b.build()
  }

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
