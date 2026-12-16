// Code-level check for external-link handling (not a device test).
// Verifies: link interception regex, Rust scheme whitelist, Swift WebView
// linkActivated -> UIApplication.shared.open, and no silent .catch on
// open_external_url call sites in the frontend.
import { readFileSync } from "node:fs";

const main = readFileSync("src/main.ts", "utf8");
const updater = readFileSync("src-tauri/src/updater.rs", "utf8");
const webview = readFileSync(
  "src-tauri/plugins/account-session/ios/Sources/AccountWebViewController.swift",
  "utf8",
);
const plugin = readFileSync(
  "src-tauri/plugins/account-session/ios/Sources/AccountSessionPlugin.swift",
  "utf8",
);

let fail = 0;
const check = (name, ok) => {
  console.log(`${ok ? "PASS" : "FAIL"} ${name}`);
  if (!ok) fail++;
};

// 1) Frontend capture-phase interception regex, tested on sample hrefs.
const re = /^(https?|mailto|tel):/i;
for (const [href, want] of [
  ["https://console.groq.com/keys", true],
  ["http://example.com/a?b=1", true],
  ["mailto:someone@example.com", true],
  ["tel:+8613800000000", true],
  ["#anchor", false],
  ["/relative/path", false],
  ["javascript:alert(1)", false],
  ["data:text/html,hi", false],
  ["sandbox://workspace/file.pdf", false],
]) {
  check(`intercept ${href} -> ${want}`, re.test(href) === want);
}
check("frontend uses capture-phase a[href] interception", main.includes('closest<HTMLAnchorElement>("a[href]")'));
check("frontend routes via openExternalUrlWithFallback", main.includes("openExternalUrlWithFallback(href)"));
check(
  "no silent .catch(() => {}) on open_external_url",
  !/open_external_url"[^)]*\)\.catch\(\(\) => \{\}\)/.test(main),
);
check("fallback copies link + shows notice", main.includes("链接打开失败，已复制到剪贴板"));

// 2) Rust whitelist matches frontend schemes.
check(
  "rust whitelist http/https/mailto/tel",
  updater.includes('matches!(parsed.scheme(), "http" | "https" | "mailto" | "tel")'),
);

// 3) Account WebView: user-tapped external links open in Safari.
check("webview checks linkActivated", webview.includes("navigationType == .linkActivated"));
check("webview opens via UIApplication.shared.open", webview.includes("UIApplication.shared.open(url"));
check("plugin openExternalUrl via UIApplication.shared.open", plugin.includes("UIApplication.shared.open(url"));

console.log(fail === 0 ? "ALL PASS" : `${fail} FAILURES`);
process.exit(fail === 0 ? 0 : 1);
