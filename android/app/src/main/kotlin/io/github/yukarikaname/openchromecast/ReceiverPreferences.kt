package io.github.yukarikaname.openchromecast

import android.content.Context
import android.content.pm.PackageManager
import android.os.Build

/** The receiver choices that must survive both the process and the device restarting. */
class ReceiverPreferences(context: Context) {
  private val appContext = context.applicationContext
  private val preferences = context.getSharedPreferences("receiver", Context.MODE_PRIVATE)
  private val television =
    context.packageManager.hasSystemFeature(PackageManager.FEATURE_LEANBACK)

  /** The Cast picker name; null keeps the platform model and app name. */
  var deviceName: String?
    get() = preferences.getString(DeviceName, null)?.trim()?.ifEmpty { null }
    set(value) {
      val name = value?.trim()?.take(64)?.ifEmpty { null }
      if (name == null) {
        preferences.edit().remove(DeviceName).apply()
      } else {
        preferences.edit().putString(DeviceName, name).apply()
      }
    }

  fun receiverName(): String =
    deviceName ?: "${Build.MODEL} (${appContext.getString(R.string.app_name)})"

  /** A television is a receiver by default; a phone joins only when its owner asks. */
  var startWithOs: Boolean
    get() = preferences.getBoolean(StartWithOs, television)
    set(value) = preferences.edit().putBoolean(StartWithOs, value).apply()

  private companion object {
    const val DeviceName = "device_name"
    const val StartWithOs = "start_with_os"
  }
}
