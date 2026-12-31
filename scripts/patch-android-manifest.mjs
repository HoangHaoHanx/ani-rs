#!/usr/bin/env node
/**
 * Đảm bảo sau khi chạy `cargo tauri android init` trên CI hoặc máy Dev,
 * project Android luôn có đủ:
 *  1. res/xml/network_security_config.xml (cho phép cleartext HTTP tới 127.0.0.1 & localhost)
 *  2. AndroidManifest.xml có quyền INTERNET, ACCESS_NETWORK_STATE, WAKE_LOCK
 *  3. Thẻ <application> khai báo android:networkSecurityConfig="@xml/network_security_config"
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

  // Xóa usesCleartextTraffic cứng nếu template Tauri sinh ra để tuân thủ domain-config riêng cho localhost
  xml = xml.replace(/android:usesCleartextTraffic="[^"]*"/g, 'android:usesCleartextTraffic="false"');

  fs.writeFileSync(manifestPath, xml, "utf8");
  console.log("[patch-android-manifest] Patched AndroidManifest.xml & network_security_config.xml successfully.");
} else {
  console.log("[patch-android-manifest] network_security_config.xml written; AndroidManifest.xml not yet generated.");
}
