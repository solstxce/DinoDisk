package com.admin.dinodisk

import android.app.NativeActivity
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.view.WindowInsetsController
import android.view.WindowManager

class MainActivity : NativeActivity() {
  companion object {
    init {
      System.loadLibrary("c++_shared")
    }
  }

  private external fun nativeOnTrimMemory()

  override fun onTrimMemory(level: Int) {
    super.onTrimMemory(level)
    try {
      nativeOnTrimMemory()
    } catch (_: UnsatisfiedLinkError) {
    }
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)

    // Render cleanly edge-to-edge while passing exact system bar + cutout insets into Slint,
    // and ensure light (white) status bar & navigation bar icons over the dark background.
    @Suppress("DEPRECATION")
    window.apply {
      addFlags(WindowManager.LayoutParams.FLAG_DRAWS_SYSTEM_BAR_BACKGROUNDS)
      statusBarColor = Color.TRANSPARENT
      navigationBarColor = Color.TRANSPARENT
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
        val lp = attributes
        lp.layoutInDisplayCutoutMode =
          if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS
          } else {
            WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
          }
        attributes = lp
      }
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
        isNavigationBarContrastEnforced = false
      }
    }

    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
      window.setDecorFitsSystemWindows(false)
      window.insetsController?.setSystemBarsAppearance(
        0,
        WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or
          WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
      )
    }
  }
}
