#!/usr/bin/env node
/**
 * Đảm bảo sau khi chạy `cargo tauri android init` trên CI hoặc máy Dev,
 * project Android luôn có đủ:
 *  1. res/xml/network_security_config.xml (cho phép cleartext HTTP tới 127.0.0.1 & localhost)
 *  2. AndroidManifest.xml có quyền INTERNET, ACCESS_NETWORK_STATE, WAKE_LOCK
 *  3. Thẻ <application> khai báo android:networkSecurityConfig="@xml/network_security_config"
 *  4. MainActivity.kt bật Third-Party Cookies cho WebView (cần cho player stream.googleapiscdn.com),
 *     MIXED_CONTENT_COMPATIBILITY_MODE (cho Local HLS Proxy 127.0.0.1), giữ sáng màn hình,
 *     và chặn popup quảng cáo mở đè lên giao diện ứng dụng.
 */
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const rootDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const androidMainDir = path.join(
  rootDir,
  "apps/ani-app/src-tauri/gen/android/app/src/main"
);
const xmlDir = path.join(androidMainDir, "res/xml");
const netSecPath = path.join(xmlDir, "network_security_config.xml");
const manifestPath = path.join(androidMainDir, "AndroidManifest.xml");
const mainActivityPath = path.join(
  androidMainDir,
  "java/io/hoanghaohanx/anirs/MainActivity.kt"
);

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

  fs.writeFileSync(manifestPath, xml, "utf8");
  console.log(
    "[patch-android-manifest] Patched AndroidManifest.xml & network_security_config.xml."
  );
}

if (fs.existsSync(mainActivityPath)) {
  fs.writeFileSync(
    mainActivityPath,
    `package io.hoanghaohanx.anirs

import android.os.Bundle
import android.view.WindowManager
import android.webkit.CookieManager
import android.webkit.WebSettings
import android.webkit.WebView

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
  }

  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    CookieManager.getInstance().setAcceptCookie(true)
    CookieManager.getInstance().setAcceptThirdPartyCookies(webView, true)
    webView.settings.mediaPlaybackRequiresUserGesture = false
    webView.settings.mixedContentMode = WebSettings.MIXED_CONTENT_COMPATIBILITY_MODE
    webView.settings.javaScriptCanOpenWindowsAutomatically = false
    webView.settings.setSupportMultipleWindows(true)
  }
}
`,
    "utf8"
  );
  console.log("[patch-android-manifest] Patched MainActivity.kt WebView settings.");
}
