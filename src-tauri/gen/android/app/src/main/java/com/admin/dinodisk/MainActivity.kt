package com.admin.dinodisk

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Color
import android.hardware.usb.UsbManager
import android.os.Build
import android.os.Bundle
import android.view.View
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
  override val handleBackNavigation: Boolean = false
  private var appWebView: WebView? = null
  private var usbReceiverRegistered = false

  private val usbReceiver = object : BroadcastReceiver() {
    override fun onReceive(context: Context?, intent: Intent?) {
      val action = intent?.action ?: return
      if (
        action == UsbSmartReader.ACTION_USB_PERMISSION ||
        action == UsbManager.ACTION_USB_DEVICE_ATTACHED ||
        action == UsbManager.ACTION_USB_DEVICE_DETACHED
      ) {
        appWebView?.post {
          appWebView?.evaluateJavascript(
            "window.dispatchEvent(new CustomEvent('dinodisk-usb-changed'))",
            null
          )
        }
      }
    }
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge(
      statusBarStyle = SystemBarStyle.dark(Color.TRANSPARENT),
      navigationBarStyle = SystemBarStyle.dark(Color.TRANSPARENT)
    )
    super.onCreate(savedInstanceState)

    val contentView = findViewById<View>(android.R.id.content)
    contentView.setBackgroundColor(Color.parseColor("#09090b"))
    ViewCompat.setOnApplyWindowInsetsListener(contentView) { view, windowInsets ->
      val insets = windowInsets.getInsets(
        WindowInsetsCompat.Type.systemBars() or
          WindowInsetsCompat.Type.displayCutout() or
          WindowInsetsCompat.Type.ime()
      )
      view.setPadding(insets.left, insets.top, insets.right, insets.bottom)
      WindowInsetsCompat.CONSUMED
    }

    val filter = IntentFilter().apply {
      addAction(UsbSmartReader.ACTION_USB_PERMISSION)
      addAction(UsbManager.ACTION_USB_DEVICE_ATTACHED)
      addAction(UsbManager.ACTION_USB_DEVICE_DETACHED)
    }
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
      ContextCompat.registerReceiver(this, usbReceiver, filter, ContextCompat.RECEIVER_NOT_EXPORTED)
    } else {
      @Suppress("DEPRECATION")
      registerReceiver(usbReceiver, filter)
    }
    usbReceiverRegistered = true

    onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
      override fun handleOnBackPressed() {
        val wv = appWebView
        if (wv == null) {
          moveTaskToBack(true)
          return
        }
        wv.evaluateJavascript(
          "window.__dinodiskHandleBack ? window.__dinodiskHandleBack() : 'exit'"
        ) { result ->
          if (result == "\"exit\"") {
            moveTaskToBack(true)
          }
        }
      }
    })
  }

  override fun onDestroy() {
    if (usbReceiverRegistered) {
      try {
        unregisterReceiver(usbReceiver)
      } catch (_: Throwable) {
      }
      usbReceiverRegistered = false
    }
    super.onDestroy()
  }

  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    appWebView = webView
  }
}
