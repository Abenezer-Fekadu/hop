package io.github.abenezerfekadu.hop

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.os.Build
import java.io.File
import java.io.InputStream
import java.util.zip.ZipFile

/**
 * Installs a downloaded version of Hop over this one, or an app received in
 * parts. Android itself refuses an update of Hop that isn't signed with the
 * same key, and always asks the user about other apps.
 */
object Updates {
  /** Told how it ended: null for success. Updating Hop ends the process instead. */
  var onResult: ((String?) -> Unit)? = null

  fun install(c: Context, apk: File) = session(c, c.packageName) { write ->
    apk.inputStream().use { write("hop", it) }
  }

  /** An app that Google Play delivered in several files, sent as one archive. */
  fun installParts(c: Context, archive: File) = session(c, null) { write ->
    ZipFile(archive).use { zip ->
      val parts = zip.entries().asSequence().filter { it.name.endsWith(".apk") }.toList()
      if (parts.isEmpty()) throw IllegalArgumentException("This isn't an app")
      parts.forEachIndexed { i, part -> zip.getInputStream(part).use { write("$i.apk", it) } }
    }
  }

  private fun session(c: Context, self: String?, fill: ((String, InputStream) -> Unit) -> Unit) {
    val installer = c.packageManager.packageInstaller
    val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL)
    if (self != null) {
      params.setAppPackageName(self)
      if (Build.VERSION.SDK_INT >= 31) {
        // After the first time, Android lets an app update itself without asking.
        params.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
      }
    }
    val id = installer.createSession(params)
    try {
      installer.openSession(id).use { session ->
        fill { name, from ->
          session.openWrite(name, 0, -1).use { out ->
            from.copyTo(out)
            session.fsync(out)
          }
        }
        val mutable = if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0
        val result = PendingIntent.getBroadcast(
          c, id, Intent(c, InstallReceiver::class.java), PendingIntent.FLAG_UPDATE_CURRENT or mutable
        )
        session.commit(result.intentSender)
      }
    } catch (e: Exception) {
      installer.abandonSession(id)
      throw e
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
      PackageInstaller.STATUS_SUCCESS -> Updates.onResult?.invoke(null)
      // Either the user said no, or Play Protect did.
      PackageInstaller.STATUS_FAILURE_ABORTED -> {
        val why = intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE).orEmpty()
        Updates.onResult?.invoke(if ("VERIFICATION" in why) "verification" else "aborted")
      }
      else -> Updates.onResult?.invoke(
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
