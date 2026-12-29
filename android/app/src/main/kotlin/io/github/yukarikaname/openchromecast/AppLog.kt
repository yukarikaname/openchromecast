package io.github.yukarikaname.openchromecast

import android.content.Context
import android.content.Intent
import android.util.Log
import androidx.core.content.FileProvider
import java.io.File
import java.io.FileOutputStream
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * Every log line goes to logcat and to a file the Export log action can share. A phone or a television
 * usually cannot run adb, so the file is what a bug report carries back.
 */
object AppLog {
  private const val FileName = "openchromecast.log"
  private val lock = Any()
  private val stamp = SimpleDateFormat("MM-dd HH:mm:ss.SSS", Locale.US)

  lateinit var file: File
    private set

  /** Point the log at the app's files directory; each process starts a fresh log. */
  fun init(context: Context) {
    if (::file.isInitialized) return
    file = File(context.filesDir, FileName)
    runCatching {
      file.parentFile?.mkdirs()
      file.writeText("")
    }
  }

  fun i(tag: String, message: String) {
    Log.i(tag, message)
    write("I", tag, message, null)
  }

  fun w(tag: String, message: String, error: Throwable? = null) {
    if (error == null) Log.w(tag, message) else Log.w(tag, message, error)
    write("W", tag, message, error)
  }

  fun e(tag: String, message: String, error: Throwable? = null) {
    if (error == null) Log.e(tag, message) else Log.e(tag, message, error)
    write("E", tag, message, error)
  }

  private fun write(level: String, tag: String, message: String, error: Throwable?) {
    if (!::file.isInitialized) return
    val line =
      buildString {
        append(stamp.format(Date()))
        append(' ')
        append(level)
        append('/')
        append(tag)
        append(": ")
        append(message)
        if (error != null) {
          append('\n')
          append(Log.getStackTraceString(error))
        }
        append('\n')
      }
    synchronized(lock) {
      try {
        FileOutputStream(file, true).use { it.write(line.toByteArray()) }
      } catch (ignored: Exception) {
        // A full disk or a closed file must not take the cast down; logcat still has the line.
      }
    }
  }

  /** Share the file through the system chooser; it stays inside the app sandbox until the user sends it. */
  fun share(context: Context) {
    if (!::file.isInitialized) return
    val uri = FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", file)
    val send =
      Intent(Intent.ACTION_SEND).apply {
        type = "text/plain"
        putExtra(Intent.EXTRA_STREAM, uri)
        putExtra(Intent.EXTRA_SUBJECT, "OpenCast Receiver log")
        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
      }
    context.startActivity(
      Intent.createChooser(send, "Share log").addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    )
  }
}
