#!/usr/bin/env node
/**
 * Patch tự động cho Android sau khi chạy `pnpm tauri android init`:
 *  1. res/xml/network_security_config.xml (cho phép cleartext HTTP tới 127.0.0.1 & localhost)
 *  2. AndroidManifest.xml: INTERNET, ACCESS_NETWORK_STATE, WAKE_LOCK + supportsPictureInPicture="true"
 *  3. RustWebChromeClient.kt: kích hoạt onShowCustomView / onHideCustomView thật (thay cho bản mặc định tự hủy fullscreen của Tauri)
 *  4. MainActivity.kt: Immersive Fullscreen xoay ngang + Native Android Picture-in-Picture (16:9, giữ video chạy mượt khi ở trạng thái Paused của PiP) + Third-Party Cookies + chặn popup
 *  5. ProGuard: giữ toàn bộ @JavascriptInterface trên AniAndroidBridge khi build Release APK (R8)
 */
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const rootDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const androidAppDir = path.join(
  rootDir,
  "apps/ani-app/src-tauri/gen/android/app"
);
const androidMainDir = path.join(androidAppDir, "src/main");
const xmlDir = path.join(androidMainDir, "res/xml");
const netSecPath = path.join(xmlDir, "network_security_config.xml");
const manifestPath = path.join(androidMainDir, "AndroidManifest.xml");
const javaPkgDir = path.join(androidMainDir, "java/io/hoanghaohanx/anirs");
const mainActivityPath = path.join(javaPkgDir, "MainActivity.kt");
const chromeClientPath = path.join(javaPkgDir, "RustWebChromeClient.kt");
const proguardWryPath = path.join(androidAppDir, "proguard-wry.pro");
const proguardRulesPath = path.join(androidAppDir, "proguard-rules.pro");

// 1. network_security_config.xml
fs.mkdirSync(xmlDir, { recursive: true });
fs.writeFileSync(
  netSecPath,
  `<?xml version="1.0" encoding="utf-8"?>
<network-security-config>
    <base-config cleartextTrafficPermitted="false" />
    <domain-config cleartextTrafficPermitted="true">
        <domain includeSubdomains="false">127.0.0.1</domain>
        <domain includeSubdomains="false">localhost</domain>
    </domain-config>
</network-security-config>
`,
  "utf8"
);

// 2. AndroidManifest.xml (Permissions + networkSecurityConfig + Picture-in-Picture)
if (fs.existsSync(manifestPath)) {
  let xml = fs.readFileSync(manifestPath, "utf8");

  const requiredPerms = [
    "android.permission.INTERNET",
    "android.permission.ACCESS_NETWORK_STATE",
    "android.permission.WAKE_LOCK",
  ];
  for (const perm of requiredPerms) {
    if (!xml.includes(perm)) {
      xml = xml.replace(
        "<application",
        `<uses-permission android:name="${perm}" />\n    <application`
      );
    }
  }

  if (!xml.includes("android:networkSecurityConfig")) {
    xml = xml.replace(
      "<application",
      `<application\n        android:networkSecurityConfig="@xml/network_security_config"`
    );
  }

  xml = xml.replace(
    /android:usesCleartextTraffic="[^"]*"/g,
    'android:usesCleartextTraffic="false"'
  );

  if (!xml.includes("android:supportsPictureInPicture")) {
    xml = xml.replace(
      "<activity",
      `<activity\n            android:supportsPictureInPicture="true"\n            android:resizeableActivity="true"`
    );
  }

  fs.writeFileSync(manifestPath, xml, "utf8");
  console.log("[patch-android] Patched AndroidManifest.xml (PiP + networkSecurityConfig).");
}

// 3. Patch RustWebChromeClient.kt để mở khóa Fullscreen video/iframe trên Android WebView
if (fs.existsSync(chromeClientPath)) {
  let kt = fs.readFileSync(chromeClientPath, "utf8");
  const showRegex =
    /override\s+fun\s+onShowCustomView\s*\(\s*view:\s*View\s*,\s*callback:\s*CustomViewCallback\s*\)\s*\{[\s\S]*?super\.onShowCustomView\(view,\s*callback\)\s*\}/;
  const hideRegex =
    /override\s+fun\s+onHideCustomView\s*\(\s*\)\s*\{[\s\S]*?super\.onHideCustomView\(\)\s*\}/;

  if (!showRegex.test(kt) || !hideRegex.test(kt)) {
    throw new Error(
      "[patch-android] Could not locate onShowCustomView/onHideCustomView in RustWebChromeClient.kt"
    );
  }

  kt = kt.replace(
    showRegex,
    `override fun onShowCustomView(view: View, callback: CustomViewCallback) {
    val mainAct = activity as? MainActivity
    if (mainAct != null) {
      mainAct.showCustomFullscreenView(view, callback)
    } else {
      callback.onCustomViewHidden()
      super.onShowCustomView(view, callback)
    }
  }`
  );

  kt = kt.replace(
    hideRegex,
    `override fun onHideCustomView() {
    val mainAct = activity as? MainActivity
    if (mainAct != null) {
      mainAct.hideCustomFullscreenView()
    } else {
      super.onHideCustomView()
    }
  }`
  );

  fs.writeFileSync(chromeClientPath, kt, "utf8");
  console.log("[patch-android] Patched RustWebChromeClient.kt for native Fullscreen.");
}

// 4. Patch MainActivity.kt (Fullscreen Immersive Landscape + Native 16:9 PiP + Resume WebView in PiP)
if (fs.existsSync(mainActivityPath)) {
  fs.writeFileSync(
    mainActivityPath,
    `package io.hoanghaohanx.anirs

import android.app.PictureInPictureParams
import android.content.pm.ActivityInfo
import android.content.res.Configuration
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.util.Rational
import android.view.View
import android.view.ViewGroup
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.WindowManager
import android.webkit.CookieManager
import android.webkit.JavascriptInterface
import android.webkit.WebChromeClient
import android.webkit.WebSettings
import android.webkit.WebView
import android.widget.FrameLayout
import androidx.activity.OnBackPressedCallback

class AniAndroidBridge(private val activity: MainActivity) {
  @JavascriptInterface
  fun setNativeFullscreen(enable: Boolean) {
    activity.runOnUiThread {
      activity.applyImmersiveLandscape(enable)
    }
  }

  @JavascriptInterface
  fun enterPip(): Boolean {
    return activity.requestEnterPip()
  }

  @JavascriptInterface
  fun setWatchingVideo(watching: Boolean) {
    activity.isWatchingVideo = watching
  }

  @JavascriptInterface
  fun isPipSupported(): Boolean {
    return Build.VERSION.SDK_INT >= Build.VERSION_CODES.O
  }
}

class MainActivity : TauriActivity() {
  private var customFullscreenView: View? = null
  private var customViewCallback: WebChromeClient.CustomViewCallback? = null
  private var isCssFullscreen: Boolean = false
  private var appWebView: WebView? = null
  @Volatile var isWatchingVideo: Boolean = false

  private val fullscreenBackCallback = object : OnBackPressedCallback(false) {
    override fun handleOnBackPressed() {
      if (customFullscreenView != null) {
        hideCustomFullscreenView()
      } else if (isCssFullscreen) {
        applyImmersiveLandscape(false)
        notifyJs("ani-fullscreen-exit", "{}")
      }
    }
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    onBackPressedDispatcher.addCallback(this, fullscreenBackCallback)
  }

  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    appWebView = webView
    CookieManager.getInstance().setAcceptCookie(true)
    CookieManager.getInstance().setAcceptThirdPartyCookies(webView, true)
    webView.settings.mediaPlaybackRequiresUserGesture = false
    webView.settings.mixedContentMode = WebSettings.MIXED_CONTENT_COMPATIBILITY_MODE
    webView.settings.javaScriptCanOpenWindowsAutomatically = false
    webView.settings.setSupportMultipleWindows(true)
    webView.addJavascriptInterface(AniAndroidBridge(this), "AniAndroid")
  }

  fun showCustomFullscreenView(view: View, callback: WebChromeClient.CustomViewCallback) {
    if (customFullscreenView != null) {
      callback.onCustomViewHidden()
      return
    }
    val decor = window.decorView as ViewGroup
    view.setBackgroundColor(Color.BLACK)
    decor.addView(
      view,
      FrameLayout.LayoutParams(
        ViewGroup.LayoutParams.MATCH_PARENT,
        ViewGroup.LayoutParams.MATCH_PARENT
      )
    )
    customFullscreenView = view
    customViewCallback = callback
    fullscreenBackCallback.isEnabled = true
    setSystemBarsHidden(true)
    requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
  }

  fun hideCustomFullscreenView() {
    val view = customFullscreenView ?: return
    val decor = window.decorView as ViewGroup
    decor.removeView(view)
    customFullscreenView = null
    customViewCallback?.onCustomViewHidden()
    customViewCallback = null
    fullscreenBackCallback.isEnabled = isCssFullscreen
    if (!isCssFullscreen) {
      setSystemBarsHidden(false)
      requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
    }
  }

  fun applyImmersiveLandscape(enable: Boolean) {
    isCssFullscreen = enable
    fullscreenBackCallback.isEnabled = enable || customFullscreenView != null
    setSystemBarsHidden(enable || customFullscreenView != null)
    requestedOrientation = if (enable || customFullscreenView != null) {
      ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
    } else {
      ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
    }
  }

  private fun setSystemBarsHidden(hidden: Boolean) {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
      val controller = window.insetsController ?: return
      if (hidden) {
        controller.hide(WindowInsets.Type.statusBars() or WindowInsets.Type.navigationBars())
        controller.systemBarsBehavior =
          WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
      } else {
        controller.show(WindowInsets.Type.statusBars() or WindowInsets.Type.navigationBars())
      }
    } else {
      @Suppress("DEPRECATION")
      window.decorView.systemUiVisibility = if (hidden) {
        View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY or
          View.SYSTEM_UI_FLAG_FULLSCREEN or
          View.SYSTEM_UI_FLAG_HIDE_NAVIGATION or
          View.SYSTEM_UI_FLAG_LAYOUT_STABLE or
          View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN or
          View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
      } else {
        View.SYSTEM_UI_FLAG_VISIBLE
      }
    }
  }

  fun requestEnterPip(): Boolean {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return false
    runOnUiThread {
      try {
        notifyJs("ani-pip-change", "{\\"active\\":true}")
        val params = PictureInPictureParams.Builder()
          .setAspectRatio(Rational(16, 9))
          .build()
        enterPictureInPictureMode(params)
        appWebView?.onResume()
      } catch (_: Exception) {
      }
    }
    return true
  }

  override fun onUserLeaveHint() {
    super.onUserLeaveHint()
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && (isWatchingVideo || customFullscreenView != null)) {
      try {
        notifyJs("ani-pip-change", "{\\"active\\":true}")
        val params = PictureInPictureParams.Builder()
          .setAspectRatio(Rational(16, 9))
          .build()
        enterPictureInPictureMode(params)
        appWebView?.onResume()
      } catch (_: Exception) {
      }
    }
  }

  override fun onPause() {
    super.onPause()
    // Khi Android vào chế độ Picture-in-Picture, Activity chuyển sang trạng thái Paused;
    // cần giữ WebView onResume() để luồng video trong cửa sổ nổi tiếp tục phát mượt không bị đứng hình!
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N && isInPictureInPictureMode) {
      appWebView?.onResume()
    }
  }

  override fun onPictureInPictureModeChanged(
    isInPictureInPictureMode: Boolean,
    newConfig: Configuration
  ) {
    super.onPictureInPictureModeChanged(isInPictureInPictureMode, newConfig)
    if (isInPictureInPictureMode) {
      appWebView?.onResume()
    }
    notifyJs("ani-pip-change", "{\\"active\\":$isInPictureInPictureMode}")
  }

  private fun notifyJs(eventName: String, detailJson: String) {
    val wv = appWebView ?: return
    wv.post {
      wv.evaluateJavascript(
        "window.dispatchEvent(new CustomEvent('$eventName', { detail: $detailJson }));",
        null
      )
    }
  }
}
`,
    "utf8"
  );
  console.log("[patch-android] Patched MainActivity.kt (Fullscreen + Native PiP).");
}

// 5. Bảo vệ @JavascriptInterface khỏi bị R8 xóa khi đóng gói bản Release APK
const keepRules = `
-keep class io.hoanghaohanx.anirs.AniAndroidBridge {
  public <init>(...);
  @android.webkit.JavascriptInterface public <methods>;
}
-keepclassmembers class * {
  @android.webkit.JavascriptInterface <methods>;
}
`;
if (fs.existsSync(proguardWryPath)) {
  const cur = fs.readFileSync(proguardWryPath, "utf8");
  if (!cur.includes("AniAndroidBridge")) {
    fs.appendFileSync(proguardWryPath, keepRules, "utf8");
  }
} else if (fs.existsSync(androidAppDir)) {
  fs.appendFileSync(proguardRulesPath, keepRules, "utf8");
}
