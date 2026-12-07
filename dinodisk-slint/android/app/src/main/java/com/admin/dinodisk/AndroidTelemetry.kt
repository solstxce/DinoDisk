package com.admin.dinodisk

import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.Uri
import android.os.BatteryManager
import android.os.Build
import android.os.Environment
import android.os.PowerManager
import android.os.StatFs
import android.os.SystemClock
import android.os.storage.StorageManager
import android.provider.Settings
import android.view.WindowInsets
import android.view.WindowManager
import org.json.JSONArray
import org.json.JSONObject

object AndroidTelemetry {
  @JvmStatic
  fun getSafeInsetsDp(context: Context): String {
    val density = context.resources.displayMetrics.density.coerceAtLeast(1f)
    var topPx = 0
    var bottomPx = 0
    var leftPx = 0
    var rightPx = 0

    try {
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
        val wm = context.getSystemService(Context.WINDOW_SERVICE) as? WindowManager
        val insets = wm?.currentWindowMetrics?.windowInsets?.getInsetsIgnoringVisibility(
          WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout()
        )
        if (insets != null) {
          topPx = insets.top
          bottomPx = insets.bottom
          leftPx = insets.left
          rightPx = insets.right
        }
      }
    } catch (_: Throwable) {
    }

    // Fallback to system dimens if WindowMetrics returned 0
    if (topPx <= 0) {
      val id = context.resources.getIdentifier("status_bar_height", "dimen", "android")
      if (id > 0) topPx = context.resources.getDimensionPixelSize(id)
    }
    if (bottomPx <= 0) {
      val id = context.resources.getIdentifier("navigation_bar_height", "dimen", "android")
      if (id > 0) bottomPx = context.resources.getDimensionPixelSize(id)
    }

    val obj = JSONObject()
    obj.put("top", (topPx / density).toDouble())
    obj.put("bottom", (bottomPx / density).toDouble())
    obj.put("left", (leftPx / density).toDouble())
    obj.put("right", (rightPx / density).toDouble())
    return obj.toString()
  }

  @JvmStatic
  fun isPowerSaveMode(context: Context): Boolean {
    return try {
      val pm = context.getSystemService(Context.POWER_SERVICE) as? PowerManager
      pm?.isPowerSaveMode == true
    } catch (_: Throwable) {
      false
    }
  }

  @JvmStatic
  fun ensureStoragePermission(context: Context): Boolean {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
      if (Environment.isExternalStorageManager()) {
        return true
      }
      try {
        val intent = Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION).apply {
          data = Uri.parse("package:${context.packageName}")
          addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        context.startActivity(intent)
      } catch (_: Throwable) {
        try {
          val fallback = Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION).apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
          }
          context.startActivity(fallback)
        } catch (_: Throwable) {
        }
      }
      return false
    }
    return true
  }

  @JvmStatic
  fun listVolumesJson(context: Context): String {
    val volumes = JSONArray()
    val seenPaths = HashSet<String>()

    // 1. Internal Storage (/storage/emulated/0 backed by /data StatFs)
    try {
      val dataDir = Environment.getDataDirectory()
      val stat = StatFs(dataDir.path)
      val total = stat.totalBytes
      val free = stat.freeBytes
      val used = (total - free).coerceAtLeast(0L)
      val internalPath = "/storage/emulated/0"
      seenPaths.add(internalPath)
      seenPaths.add(dataDir.path)
      volumes.put(JSONObject().apply {
        put("id", "internal")
        put("name", "Internal Storage")
        put("path", internalPath)
        put("removable", false)
        put("totalBytes", total)
        put("usedBytes", used)
        put("availBytes", stat.availableBytes)
      })
    } catch (_: Throwable) {
    }

    // 2. External SD / USB OTG via StorageManager (API 30+ directory, API 24-29 uuid fallback)
    try {
      val sm = context.getSystemService(Context.STORAGE_SERVICE) as? StorageManager
      if (sm != null) {
        for (vol in sm.storageVolumes) {
          if (vol.isPrimary) continue
          val dir = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            vol.directory
          } else {
            vol.uuid?.let { java.io.File("/storage/$it") }
          } ?: continue
          if (!dir.exists() || !seenPaths.add(dir.path)) continue
          try {
            val stat = StatFs(dir.path)
            val total = stat.totalBytes
            if (total <= 0L) continue
            val used = (total - stat.freeBytes).coerceAtLeast(0L)
            volumes.put(JSONObject().apply {
              put("id", vol.uuid ?: dir.name)
              put("name", vol.getDescription(context) ?: "External Storage")
              put("path", dir.path)
              put("removable", true)
              put("totalBytes", total)
              put("usedBytes", used)
              put("availBytes", stat.availableBytes)
            })
          } catch (_: Throwable) {
          }
        }
      }
    } catch (_: Throwable) {
    }

    // 3. Fallback via getExternalFilesDirs(null) (catches USB OTG on MIUI/HyperOS)
    try {
      val dirs = context.getExternalFilesDirs(null)
      if (dirs != null) {
        for (f in dirs) {
          if (f == null) continue
          val p = f.absolutePath
          val idx = p.indexOf("/Android/data/")
          if (idx <= 0) continue
          val rootPath = p.substring(0, idx)
          if (rootPath.startsWith("/storage/emulated") || !seenPaths.add(rootPath)) continue
          try {
            val stat = StatFs(rootPath)
            val total = stat.totalBytes
            if (total <= 0L) continue
            val used = (total - stat.freeBytes).coerceAtLeast(0L)
            val label = rootPath.substringAfterLast('/')
            volumes.put(JSONObject().apply {
              put("id", label)
              put("name", "External Drive ($label)")
              put("path", rootPath)
              put("removable", true)
              put("totalBytes", total)
              put("usedBytes", used)
              put("availBytes", stat.availableBytes)
            })
          } catch (_: Throwable) {
          }
        }
      }
    } catch (_: Throwable) {
    }

    return volumes.toString()
  }

  @JvmStatic
  fun collectJson(context: Context): String {
    val root = JSONObject()

    // 1. Device identity (no permissions required)
    root.put("manufacturer", Build.MANUFACTURER ?: "")
    root.put("model", Build.MODEL ?: "")
    root.put("hardware", Build.HARDWARE ?: "")
    root.put("board", Build.BOARD ?: "")
    root.put("androidVersion", Build.VERSION.RELEASE ?: "")
    root.put("displayId", Build.DISPLAY ?: "")
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
      root.put("socModel", Build.SOC_MODEL ?: "")
    } else {
      root.put("socModel", "")
    }

    // 2. Power-On Time (uptime since boot including deep sleep) & Boot Count (Power Cycles)
    val uptimeMs = SystemClock.elapsedRealtime()
    root.put("uptimeMs", uptimeMs)

    val bootCount = try {
      Settings.Global.getInt(context.contentResolver, Settings.Global.BOOT_COUNT, -1)
    } catch (_: Throwable) {
      -1
    }
    if (bootCount >= 0) {
      root.put("bootCount", bootCount)
    }

    // 3. Battery & Thermal via sticky ACTION_BATTERY_CHANGED (no permissions, works on all non-rooted phones)
    try {
      val batteryIntent = context.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
      if (batteryIntent != null) {
        val tempTenths = batteryIntent.getIntExtra(BatteryManager.EXTRA_TEMPERATURE, Int.MIN_VALUE)
        if (tempTenths != Int.MIN_VALUE && tempTenths > -500 && tempTenths < 1500) {
          root.put("batteryTempC", tempTenths / 10.0)
        }
        val level = batteryIntent.getIntExtra(BatteryManager.EXTRA_LEVEL, -1)
        val scale = batteryIntent.getIntExtra(BatteryManager.EXTRA_SCALE, 100)
        if (level >= 0 && scale > 0) {
          root.put("batteryPercent", (level * 100) / scale)
        }
        val voltageMv = batteryIntent.getIntExtra(BatteryManager.EXTRA_VOLTAGE, -1)
        if (voltageMv > 0) {
          root.put("batteryVoltageMv", voltageMv)
        }
        val healthCode = batteryIntent.getIntExtra(BatteryManager.EXTRA_HEALTH, BatteryManager.BATTERY_HEALTH_UNKNOWN)
        root.put("batteryHealth", when (healthCode) {
          BatteryManager.BATTERY_HEALTH_GOOD -> "Good"
          BatteryManager.BATTERY_HEALTH_OVERHEAT -> "Overheat"
          BatteryManager.BATTERY_HEALTH_DEAD -> "Dead"
          BatteryManager.BATTERY_HEALTH_OVER_VOLTAGE -> "Over Voltage"
          BatteryManager.BATTERY_HEALTH_UNSPECIFIED_FAILURE -> "Failure"
          BatteryManager.BATTERY_HEALTH_COLD -> "Cold"
          else -> "Unknown"
        })
        val statusCode = batteryIntent.getIntExtra(BatteryManager.EXTRA_STATUS, BatteryManager.BATTERY_STATUS_UNKNOWN)
        root.put("batteryStatus", when (statusCode) {
          BatteryManager.BATTERY_STATUS_CHARGING -> "Charging"
          BatteryManager.BATTERY_STATUS_DISCHARGING -> "Discharging"
          BatteryManager.BATTERY_STATUS_FULL -> "Full"
          BatteryManager.BATTERY_STATUS_NOT_CHARGING -> "Not Charging"
          else -> "Unknown"
        })
        // Android 14+ (API 34): official battery cycle count without root
        if (Build.VERSION.SDK_INT >= 34) {
          val cycles = batteryIntent.getIntExtra("android.os.extra.CYCLE_COUNT", -1)
          if (cycles >= 0) {
            root.put("batteryCycleCount", cycles)
          }
        }
      }
    } catch (_: Throwable) {
    }

    // 4. Thermal status & headroom via PowerManager (API 29+/30+, no root)
    try {
      val pm = context.getSystemService(Context.POWER_SERVICE) as? PowerManager
      if (pm != null && Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
        val tStatus = pm.currentThermalStatus
        root.put("thermalStatus", when (tStatus) {
          PowerManager.THERMAL_STATUS_NONE -> "Normal"
          PowerManager.THERMAL_STATUS_LIGHT -> "Light Throttling"
          PowerManager.THERMAL_STATUS_MODERATE -> "Moderate Throttling"
          PowerManager.THERMAL_STATUS_SEVERE -> "Severe Throttling"
          PowerManager.THERMAL_STATUS_CRITICAL -> "Critical"
          PowerManager.THERMAL_STATUS_EMERGENCY -> "Emergency"
          PowerManager.THERMAL_STATUS_SHUTDOWN -> "Shutdown"
          else -> "Unknown"
        })
        root.put("thermalStatusCode", tStatus)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
          val headroom = pm.getThermalHeadroom(0)
          if (!headroom.isNaN() && headroom >= 0f) {
            root.put("thermalHeadroom", headroom.toDouble())
          }
        }
      }
    } catch (_: Throwable) {
    }

    // 5. Internal & External Storage Volumes via StatFs + StorageManager (no root)
    val volumes = JSONArray()
    val seenPaths = HashSet<String>()

    try {
      val dataDir = Environment.getDataDirectory()
      val stat = StatFs(dataDir.path)
      val total = stat.totalBytes
      val avail = stat.availableBytes
      val free = stat.freeBytes
      val used = (total - free).coerceAtLeast(0L)
      seenPaths.add(dataDir.path)
      volumes.put(JSONObject().apply {
        put("id", "internal")
        put("name", "Internal Storage")
        put("path", dataDir.path)
        put("removable", false)
        put("totalBytes", total)
        put("usedBytes", used)
        put("availBytes", avail)
      })
    } catch (_: Throwable) {
    }

    try {
      val sm = context.getSystemService(Context.STORAGE_SERVICE) as? StorageManager
      if (sm != null && Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
        for (vol in sm.storageVolumes) {
          if (vol.isPrimary) continue
          val dir = vol.directory ?: continue
          if (!dir.exists() || !seenPaths.add(dir.path)) continue
          try {
            val stat = StatFs(dir.path)
            val total = stat.totalBytes
            if (total <= 0L) continue
            val avail = stat.availableBytes
            val free = stat.freeBytes
            val used = (total - free).coerceAtLeast(0L)
            volumes.put(JSONObject().apply {
              put("id", vol.uuid ?: dir.name)
              put("name", vol.getDescription(context) ?: "External Storage")
              put("path", dir.path)
              put("removable", vol.isRemovable)
              put("totalBytes", total)
              put("usedBytes", used)
              put("availBytes", avail)
            })
          } catch (_: Throwable) {
          }
        }
      }
    } catch (_: Throwable) {
    }

    root.put("volumes", volumes)
    root.put("usbDevices", UsbSmartReader.scanUsbDevices(context))
    return root.toString()
  }

  /**
   * Lightweight HTTP GET using Android's built-in HttpURLConnection (zero Rust TLS/HTTP bloat).
   * Used for on-demand Google Fonts downloading & disk caching.
   */
  @JvmStatic
  fun fetchUrlBytes(urlStr: String, userAgent: String): ByteArray? {
    return try {
      val conn = java.net.URL(urlStr).openConnection() as java.net.HttpURLConnection
      conn.connectTimeout = 8000
      conn.readTimeout = 10000
      conn.instanceFollowRedirects = true
      if (userAgent.isNotEmpty()) {
        conn.setRequestProperty("User-Agent", userAgent)
      }
      if (conn.responseCode in 200..299) {
        conn.inputStream.use { input ->
          val out = java.io.ByteArrayOutputStream()
          val buf = ByteArray(8192)
          var total = 0
          while (true) {
            val n = input.read(buf)
            if (n <= 0) break
            total += n
            if (total > 4 * 1024 * 1024) break
            out.write(buf, 0, n)
          }
          out.toByteArray()
        }
      } else {
        null
      }
    } catch (_: Throwable) {
      null
    }
  }
}
