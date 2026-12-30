package io.github.abenezerfekadu.hop

import android.Manifest
import android.app.Activity
import android.app.DownloadManager
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.drawable.ColorDrawable
import android.media.MediaScannerConnection
import android.net.ConnectivityManager
import android.net.LinkProperties
import android.net.Network
import android.net.Uri
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Environment
import android.os.ParcelFileDescriptor
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import android.provider.OpenableColumns
import android.provider.Settings
import android.util.Base64
import android.util.Size
import android.webkit.MimeTypeMap
import android.webkit.WebView
import androidx.activity.result.ActivityResult
import androidx.appcompat.app.AppCompatActivity
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import androidx.core.graphics.drawable.toBitmap
import androidx.core.view.WindowCompat
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Channel
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSArray
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.ByteArrayOutputStream
import java.io.File
import java.util.UUID
import java.util.concurrent.Executors
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream

@InvokeArg
class WatchArgs {
  lateinit var channel: Channel
}

/** What the Rust side can't do on Android by itself. See src/phone.rs. */
@TauriPlugin
class HopPlugin(private val activity: Activity) : Plugin(activity) {
  private val work = Executors.newSingleThreadExecutor()
  private val multicast = activity.applicationContext.getSystemService(WifiManager::class.java)
    .createMulticastLock("hop:foreground").apply { setReferenceCounted(false) }
  private val outbox = File(activity.cacheDir, "outbox")
  private var events: Channel? = null
  private var shared: Intent? = null
  private var visible = false
  private var askedToNotify = false
  private var afterSettings: (() -> Unit)? = null

  override fun load(webView: WebView) {
    outbox.deleteRecursively()
    val again = activity.intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0
    if (!again && isShare(activity.intent)) shared = activity.intent
    if (needsStoragePermission()) {
      activity.requestPermissions(arrayOf(Manifest.permission.WRITE_EXTERNAL_STORAGE), 0)
    }
    activity.getSystemService(ConnectivityManager::class.java)
      .registerDefaultNetworkCallback(object : ConnectivityManager.NetworkCallback() {
        override fun onLinkPropertiesChanged(network: Network, properties: LinkProperties) = tell("network")
        override fun onLost(network: Network) = tell("network")
      })
    ActionReceiver.handler = ::tell
    // The app may already be on screen by the time this loads.
    multicast.acquire()
    visible = true
  }

  override fun onResume(activity: AppCompatActivity) {
    visible = true
    multicast.acquire()
    Notices.clearAttention(activity)
    tell("network")
    afterSettings?.also { afterSettings = null }?.invoke()
  }

  override fun onPause(activity: AppCompatActivity) {
    visible = false
    multicast.release()
  }

  override fun onNewIntent(intent: Intent) {
    if (!isShare(intent)) return
    shared = intent
    tell("shared")
  }

  private fun isShare(i: Intent) =
    i.action == Intent.ACTION_SEND || i.action == Intent.ACTION_SEND_MULTIPLE

  private fun tell(kind: String) {
    events?.send(JSObject().put("kind", kind) as JSObject)
  }

  private fun needsStoragePermission() = Build.VERSION.SDK_INT <= 29 &&
    ContextCompat.checkSelfPermission(activity, Manifest.permission.WRITE_EXTERNAL_STORAGE) !=
    PackageManager.PERMISSION_GRANTED

  /** Runs file work off the main thread and reports any failure. */
  private fun background(invoke: Invoke, block: () -> JSObject?) {
    work.execute {
      try {
        invoke.resolve(block())
      } catch (e: Exception) {
        invoke.reject(e.message ?: e.javaClass.simpleName)
      }
    }
  }

  @Command
  fun watch(invoke: Invoke) {
    events = invoke.parseArgs(WatchArgs::class.java).channel
    invoke.resolve()
  }

  @Command
  fun device(invoke: Invoke) {
    val name = Settings.Global.getString(activity.contentResolver, Settings.Global.DEVICE_NAME)
    val folder = if (needsStoragePermission()) {
      activity.getExternalFilesDir(null) ?: activity.filesDir
    } else {
      File(Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS), "Hop")
    }
    val out = JSObject()
    out.put("name", if (name.isNullOrBlank()) Build.MODEL else name)
    out.put("downloads", folder.path)
    val pm = activity.packageManager
    val tv = pm.hasSystemFeature(PackageManager.FEATURE_LEANBACK)
    out.put("tv", tv)
    out.put("files", !tv || canChoose(Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*")))
    out.put("folders", !tv || canChoose(Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)))
    out.put("camera", !tv && pm.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY))
    invoke.resolve(out)
  }

  /** TVs often lack the system's file picker and only have a stand-in that says so. */
  private fun canChoose(intent: Intent): Boolean {
    val found = intent.resolveActivity(activity.packageManager)?.packageName ?: return false
    return !found.contains("stub", ignoreCase = true)
  }

  // ---- Choosing what to send ----

  @Command
  fun pick(invoke: Invoke) {
    val files = Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
      .setType("*/*").putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
    // The newer photo picker replaces file names with numbers, so photos come
    // through the document picker too, which keeps them.
    val intent = when (invoke.getArgs().getString("kind")) {
      "folder" -> Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)
      "media" -> files.putExtra(Intent.EXTRA_MIME_TYPES, arrayOf("image/*", "video/*"))
      "audio" -> files.setType("audio/*")
      else -> files
    }
    startActivityForResult(invoke, intent, "picked")
  }

  @ActivityCallback
  fun picked(invoke: Invoke, result: ActivityResult) = background(invoke) {
    val data = result.data
    val found = JSArray()
    if (result.resultCode == Activity.RESULT_OK && data != null) {
      val single = data.data
      if (invoke.getArgs().getString("kind") == "folder") {
        if (single != null) found.put(selection(tree(single)))
      } else {
        val uris = uris(data.clipData).ifEmpty { listOfNotNull(single) }
        withPictures(uris, found)
      }
    }
    items(found)
  }

  /** What another app shared with Hop, once. */
  @Command
  fun takeShared(invoke: Invoke) = background(invoke) {
    val intent = shared
    shared = null
    val found = JSArray()
    if (intent != null) {
      @Suppress("DEPRECATION")
      val uris = uris(intent.clipData).ifEmpty {
        if (intent.action == Intent.ACTION_SEND_MULTIPLE) {
          intent.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM) ?: emptyList()
        } else {
          listOfNotNull(intent.getParcelableExtra<Uri>(Intent.EXTRA_STREAM))
        }
      }
      withPictures(uris, found)
      val text = intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString()
      if (uris.isEmpty() && !text.isNullOrBlank()) {
        found.put(JSObject().put("kind", "text").put("text", text))
      }
    }
    items(found)
  }

  // ---- Apps ----

  private class App(val info: ApplicationInfo, val label: String, val version: String) {
    val parts = listOf(File(info.sourceDir)) + info.splitSourceDirs.orEmpty().map(::File)
  }

  private fun app(id: String): App {
    val pm = activity.packageManager
    val info = pm.getApplicationInfo(id, 0)
    return App(info, pm.getApplicationLabel(info).toString(), pm.getPackageInfo(id, 0).versionName.orEmpty())
  }

  /** Apps the user added. What came with the phone wouldn't run elsewhere. */
  @Command
  fun apps(invoke: Invoke) = background(invoke) {
    val pm = activity.packageManager
    // TVs start some of their apps from a list of their own.
    val launch = listOf(Intent.CATEGORY_LAUNCHER, Intent.CATEGORY_LEANBACK_LAUNCHER)
      .map { Intent(Intent.ACTION_MAIN).addCategory(it) }
    val list = JSArray()
    launch.flatMap { pm.queryIntentActivities(it, 0) }.map { it.activityInfo.packageName }.distinct().map(::app)
      .filter { it.info.flags and ApplicationInfo.FLAG_SYSTEM == 0 }
      .sortedBy { it.label.lowercase() }
      .forEach {
        list.put(JSObject().apply {
          put("id", it.info.packageName)
          put("name", it.label)
          put("version", it.version)
          put("size", it.parts.sumOf(File::length))
          put("icon", picture(pm.getApplicationIcon(it.info).toBitmap(96, 96)))
        })
      }
    JSObject().apply { put("value", list) }
  }

  @Command
  fun pickApps(invoke: Invoke) = background(invoke) {
    val ids = invoke.getArgs().getJSONArray("ids")
    val found = JSArray()
    for (i in 0 until ids.length()) {
      val app = app(ids.getString(i))
      val name = clean("${app.label} ${app.version}".trim())
      val icon = picture(activity.packageManager.getApplicationIcon(app.info).toBitmap(96, 96))
      val entry = if (app.parts.size == 1) {
        entry("package:${app.info.packageName}", "$name.apk", app.parts[0].length(), 0, false)
      } else {
        // Google Play splits many apps into parts. They travel as one archive,
        // which Hop on the other phone can install.
        val dir = File(outbox, UUID.randomUUID().toString()).apply { mkdirs() }
        val archive = File(dir, "app.apks")
        ZipOutputStream(archive.outputStream().buffered(1 shl 20)).use { zip ->
          zip.setLevel(0) // They are compressed already.
          app.parts.forEach { part ->
            zip.putNextEntry(ZipEntry(part.name))
            part.inputStream().use { it.copyTo(zip, 1 shl 20) }
          }
        }
        entry(Uri.fromFile(archive).toString(), "$name.apks", archive.length(), 0, false)
      }
      found.put(selection(listOf(entry.apply { put("thumb", icon) })))
    }
    items(found)
  }

  private fun picture(bitmap: Bitmap): String {
    val out = ByteArrayOutputStream()
    @Suppress("DEPRECATION") // The newer names need Android 11.
    bitmap.compress(Bitmap.CompressFormat.WEBP, 80, out)
    return "data:image/webp;base64," + Base64.encodeToString(out.toByteArray(), Base64.NO_WRAP)
  }

  /** A preview of a photo or video, where the phone has one. */
  private fun thumbnail(uri: Uri): String? = try {
    val type = activity.contentResolver.getType(uri).orEmpty()
    if (Build.VERSION.SDK_INT >= 29 && (type.startsWith("image/") || type.startsWith("video/"))) {
      picture(activity.contentResolver.loadThumbnail(uri, Size(160, 160), null))
    } else {
      null
    }
  } catch (e: Exception) {
    null
  }

  /** For files chosen one by one. Many at once would only be slow. */
  private fun withPictures(uris: List<Uri>, found: JSArray) = uris.forEachIndexed { i, uri ->
    val entry = describe(uri)
    if (i < 24) thumbnail(uri)?.let { entry.put("thumb", it) }
    found.put(selection(listOf(entry)))
  }

  // ---- Where received files go ----

  @Command
  fun chooseFolder(invoke: Invoke) =
    startActivityForResult(invoke, Intent(Intent.ACTION_OPEN_DOCUMENT_TREE), "chosenFolder")

  @ActivityCallback
  fun chosenFolder(invoke: Invoke, result: ActivityResult) = background(invoke) {
    val uri = result.data?.data
    val out = JSObject()
    if (result.resultCode == Activity.RESULT_OK && uri != null) out.put("value", folderPath(uri))
    out
  }

  /** The engine writes plain files, which Android allows only in some folders. */
  private fun folderPath(tree: Uri): String {
    val id = DocumentsContract.getTreeDocumentId(tree)
    val downloads = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS)
    val folder = when {
      id.startsWith("primary:") -> File(Environment.getExternalStorageDirectory(), id.substringAfter(':'))
      id.startsWith("raw:") -> File(id.substringAfter(':'))
      id == "downloads" -> downloads
      else -> throw java.io.IOException("Choose a folder on the phone's own storage")
    }
    val probe = File(folder, ".hop-${UUID.randomUUID()}.bin")
    try {
      probe.writeText("test")
    } catch (e: java.io.IOException) {
      throw java.io.IOException("Android lets apps save only inside Download and Documents")
    } finally {
      probe.delete()
    }
    return folder.path
  }

  /** The scanner leaves the camera on when it is stopped while still starting. */
  @Command
  fun stopCamera(invoke: Invoke) = activity.runOnUiThread {
    val camera = ProcessCameraProvider.getInstance(activity)
    // Runs after the scanner's own listener, which is what switches it on.
    camera.addListener({
      try {
        camera.get().unbindAll()
        invoke.resolve()
      } catch (e: Exception) {
        invoke.reject(e.message ?: "camera")
      }
    }, ContextCompat.getMainExecutor(activity))
  }

  /** Paints what shows behind the system bars. */
  @Command
  fun appearance(invoke: Invoke) {
    val a = invoke.getArgs()
    val color = Color.parseColor(a.getString("color"))
    val light = a.getBoolean("dark", false) != true
    activity.runOnUiThread {
      activity.window.setBackgroundDrawable(ColorDrawable(color))
      WindowCompat.getInsetsController(activity.window, activity.window.decorView).apply {
        isAppearanceLightStatusBars = light
        isAppearanceLightNavigationBars = light
      }
      invoke.resolve()
    }
  }

  private fun items(found: JSArray) = JSObject().apply { put("items", found) }

  private fun selection(entries: List<JSObject>): JSObject {
    val list = JSArray()
    entries.forEach { list.put(it) }
    return JSObject().apply {
      put("kind", "shared")
      put("entries", list)
    }
  }

  private fun uris(clip: ClipData?): List<Uri> =
    if (clip == null) emptyList() else (0 until clip.itemCount).mapNotNull { clip.getItemAt(it).uri }

  private fun entry(uri: String, path: String, size: Long, modified: Long, dir: Boolean) =
    JSObject().apply {
      put("uri", uri)
      put("path", path)
      put("size", size)
      if (modified > 0) put("modified", modified / 1000)
      put("dir", dir)
    }

  private fun clean(name: String?) =
    name.orEmpty().replace('/', '_').replace('\\', '_').ifBlank { "file" }
      .let { if (it == "." || it == "..") "file" else it }

  private fun describe(uri: Uri): JSObject {
    // Another app must not be able to make Hop send its own private files.
    if (uri.scheme != "content" || uri.authority == "${activity.packageName}.fileprovider") {
      throw SecurityException("Only shared content can be sent")
    }
    var name: String? = null
    var modified = 0L
    activity.contentResolver.query(uri, null, null, null, null)?.use { c ->
      if (c.moveToFirst()) {
        val n = c.getColumnIndex(OpenableColumns.DISPLAY_NAME)
        if (n >= 0) name = c.getString(n)
        val m = c.getColumnIndex(Document.COLUMN_LAST_MODIFIED)
        if (m >= 0) modified = c.getLong(m)
      }
    }
    return measured(uri, clean(name ?: uri.lastPathSegment), clean(name ?: uri.lastPathSegment), modified)
  }

  /**
   * The size has to be exact before sending. Files that live in the cloud
   * don't know it until they are fetched, so those are copied first.
   */
  private fun measured(uri: Uri, name: String, path: String, modified: Long): JSObject {
    val resolver = activity.contentResolver
    val size = resolver.openFileDescriptor(uri, "r")?.use { it.statSize } ?: -1
    if (size >= 0) return entry(uri.toString(), path, size, modified, false)
    val dir = File(outbox, UUID.randomUUID().toString()).apply { mkdirs() }
    val copy = File(dir, name)
    val input = resolver.openInputStream(uri) ?: throw java.io.IOException("$name can't be opened")
    input.use { from -> copy.outputStream().use { from.copyTo(it) } }
    return entry(Uri.fromFile(copy).toString(), path, copy.length(), modified, false)
  }

  private fun tree(root: Uri): List<JSObject> {
    val out = mutableListOf<JSObject>()
    val columns = arrayOf(
      Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE,
      Document.COLUMN_LAST_MODIFIED,
    )
    val rootId = DocumentsContract.getTreeDocumentId(root)
    val rootName = activity.contentResolver
      .query(DocumentsContract.buildDocumentUriUsingTree(root, rootId), columns, null, null, null)
      ?.use { if (it.moveToFirst()) it.getString(1) else null }
    val todo = ArrayDeque(listOf(rootId to clean(rootName ?: "Folder")))
    while (todo.isNotEmpty()) {
      val (id, path) = todo.removeFirst()
      out.add(entry("", path, 0, 0, true))
      val children = DocumentsContract.buildChildDocumentsUriUsingTree(root, id)
      activity.contentResolver.query(children, columns, null, null, null)?.use { c ->
        while (c.moveToNext()) {
          val name = clean(c.getString(1))
          val at = "$path/$name"
          if (c.getString(2) == Document.MIME_TYPE_DIR) {
            todo.add(c.getString(0) to at)
          } else {
            val uri = DocumentsContract.buildDocumentUriUsingTree(root, c.getString(0))
            out.add(measured(uri, name, at, c.getLong(3)))
          }
          if (out.size > 100_000) throw IllegalStateException("The folder has over 100,000 files")
        }
      }
    }
    return out
  }

  /** Opens a picked file and hands its descriptor over to Rust, which closes it. */
  @Command
  fun open(invoke: Invoke) = background(invoke) {
    val uri = Uri.parse(invoke.getArgs().getString("uri"))
    if (uri.scheme == "file" &&
      !File(uri.path!!).canonicalPath.startsWith(outbox.canonicalPath + File.separator)
    ) {
      throw SecurityException("Not a picked file")
    }
    val fd = (if (uri.scheme == "package") {
      ParcelFileDescriptor.open(app(uri.schemeSpecificPart).parts[0], ParcelFileDescriptor.MODE_READ_ONLY)
    } else {
      activity.contentResolver.openFileDescriptor(uri, "r")
    }) ?: throw java.io.IOException("The file can't be opened")
    JSObject().apply { put("fd", fd.detachFd()) }
  }

  // ---- While transfers run ----

  @Command
  fun service(invoke: Invoke) {
    val a = invoke.getArgs()
    val keep = a.getBoolean("keep", false) == true
    if (keep && visible && !askedToNotify && !Notices.allowed(activity)) {
      askedToNotify = true
      activity.requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 0)
    }
    TransferService.update(
      activity.applicationContext, keep, a.getBoolean("busy", false) == true,
      a.getBoolean("paused", false) == true,
      a.getString("title"), a.getString("text"), a.optInt("percent", -1),
    )
    invoke.resolve()
  }

  /** Gets the user's attention, but only when they aren't already looking. */
  @Command
  fun attention(invoke: Invoke) {
    val a = invoke.getArgs()
    if (!visible) Notices.attention(activity, a.getString("title"), a.getString("text"))
    invoke.resolve()
  }

  // ---- Afterwards ----

  /** Makes received photos and videos appear in the gallery. */
  @Command
  fun index(invoke: Invoke) = background(invoke) {
    val paths = invoke.getArgs().getJSONArray("paths")
    val files = (0 until paths.length())
      .flatMap { File(paths.getString(it)).walkTopDown().filter(File::isFile).take(10_000).toList() }
      .map(File::getPath)
    if (files.isNotEmpty()) {
      MediaScannerConnection.scanFile(activity.applicationContext, files.toTypedArray(), null, null)
    }
    null
  }

  @Command
  fun show(invoke: Invoke) {
    val file = File(invoke.getArgs().getString("path"))
    if (file.extension.lowercase() == "apks") {
      return installing(invoke, "Allow Hop to install apps, then tap again") {
        Updates.installParts(activity.applicationContext, file)
      }
    }
    val opened = file.isFile && try {
      val uri = FileProvider.getUriForFile(activity, "${activity.packageName}.fileprovider", file)
      val type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(file.extension.lowercase())
      activity.startActivity(
        Intent(Intent.ACTION_VIEW).setDataAndType(uri, type ?: "*/*")
          .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
      )
      true
    } catch (e: Exception) {
      false // No app for this type; the Downloads list below still works.
    }
    try {
      if (!opened) activity.startActivity(Intent(DownloadManager.ACTION_VIEW_DOWNLOADS))
      invoke.resolve()
    } catch (e: Exception) {
      invoke.reject("No app can open this")
    }
  }

  @Command
  fun install(invoke: Invoke) = installing(invoke, "permission") {
    Updates.install(activity.applicationContext, File(invoke.getArgs().getString("path")))
  }

  /** Runs an installation and answers with its result. */
  private fun installing(invoke: Invoke, notAllowed: String, start: () -> Unit) {
    if (!activity.packageManager.canRequestPackageInstalls()) {
      try {
        activity.startActivity(
          Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${activity.packageName}"))
        )
      } catch (_: ActivityNotFoundException) {
        // Some TVs only have it somewhere in their settings.
        activity.startActivity(Intent(Settings.ACTION_SETTINGS))
      }
      // Goes on by itself when the user comes back.
      afterSettings = {
        if (activity.packageManager.canRequestPackageInstalls()) installing(invoke, notAllowed, start)
        else invoke.reject(notAllowed)
      }
      return
    }
    var answered = false
    Updates.onResult = { problem ->
      if (!answered) {
        answered = true
        if (problem == null) invoke.resolve() else invoke.reject(problem)
      }
    }
    work.execute {
      try {
        start()
      } catch (e: Exception) {
        Updates.onResult?.invoke(e.message ?: "install failed")
      }
    }
  }
}
