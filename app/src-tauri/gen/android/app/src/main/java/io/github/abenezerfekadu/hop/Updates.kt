package io.github.abenezerfekadu.hop

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.os.Build
import java.io.File

/**
 * Installs a downloaded version of Hop over this one. Android itself refuses
 * the file unless it carries the same signing key as the installed app.
 */
object Updates {
  /** Told how it ended, when it fails. Success replaces the running app. */
  var onFailure: ((String) -> Unit)? = null

  fun install(c: Context, apk: File) {
    val installer = c.packageManager.packageInstaller
    val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL)
    params.setAppPackageName(c.packageName)
    if (Build.VERSION.SDK_INT >= 31) {
      // After the first time, Android lets an app update itself without asking.
      params.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
    }
    val id = installer.createSession(params)
    installer.openSession(id).use { session ->
      session.openWrite("hop", 0, apk.length()).use { out ->
        apk.inputStream().use { it.copyTo(out) }
        session.fsync(out)
      }
      val mutable = if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0
      val result = PendingIntent.getBroadcast(
        c, id, Intent(c, InstallReceiver::class.java), PendingIntent.FLAG_UPDATE_CURRENT or mutable
      )
      session.commit(result.intentSender)
    }
  }
}

class InstallReceiver : BroadcastReceiver() {
  override fun onReceive(c: Context, intent: Intent) {
    val status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)
    when (status) {
      PackageInstaller.STATUS_PENDING_USER_ACTION -> {
        @Suppress("DEPRECATION")
        val ask = intent.getParcelableExtra<Intent>(Intent.EXTRA_INTENT) ?: return
        c.startActivity(ask.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
      }
      PackageInstaller.STATUS_SUCCESS -> {}
      PackageInstaller.STATUS_FAILURE_ABORTED -> Updates.onFailure?.invoke("aborted")
      else -> Updates.onFailure?.invoke(
        intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE) ?: "status $status"
      )
    }
  }
}

class UpdatedReceiver : BroadcastReceiver() {
  override fun onReceive(c: Context, intent: Intent) {
    if (intent.action != Intent.ACTION_MY_PACKAGE_REPLACED) return
    Notices.attention(c, "Hop was updated", "Tap to open version ${BuildConfig.VERSION_NAME}.")
  }
}
