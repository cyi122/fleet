package com.ldjx.accountmanager

import android.annotation.SuppressLint
import android.app.Activity
import android.content.MutableContextWrapper
import android.graphics.Bitmap
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.view.ViewGroup
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.FrameLayout
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature

/**
 * Offscreen account WebViews for mobile group chat web members
 * (ChatGPT/Qwen/...). Same MULTI_PROFILE profile as the foreground
 * session, attached to the activity window at an offscreen position so
 * timers/rAF/SSE keep running while the app is foregrounded, but never
 * visible or touchable. Per-account views, so group dispatch sends to
 * members in parallel (Rust caps concurrency; same account stays
 * serialized); backgrounding still suspends rendering, same limit as
 * foreground web members.
 */
internal object HiddenAccountSessions {
    private val views = linkedMapOf<String, WebView>()
    private val loadWaiters = mutableMapOf<String, MutableList<(String?) -> Unit>>()
    private val handler = Handler(Looper.getMainLooper())

    fun webView(uuid: String): WebView? = views[uuid]

    @SuppressLint("SetJavaScriptEnabled")
    fun open(
        activity: Activity,
        uuid: String,
        entryUrl: String,
        initScript: String?,
        completion: (String?) -> Unit,
    ) {
        if (!WebViewFeature.isFeatureSupported(WebViewFeature.MULTI_PROFILE)) {
            completion(
                AccountSessionLanguage.text(
                    "系统 WebView 不支持 MULTI_PROFILE",
                    "System WebView does not support MULTI_PROFILE",
                ),
            )
            return
        }
        val targetHost = Uri.parse(entryUrl).host?.lowercase() ?: ""
        val existing = views[uuid]
        if (existing != null) {
            val host = existing.url?.let { Uri.parse(it).host?.lowercase() } ?: ""
            if (host == targetHost && existing.progress >= 100) {
                completion(null)
                return
            }
            loadWaiters.getOrPut(uuid) { mutableListOf() }.add(completion)
            if (host != targetHost) {
                existing.loadUrl(entryUrl)
            }
            scheduleWatchdog(uuid)
            return
        }

        val wv = WebView(MutableContextWrapper(activity.applicationContext))
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            runCatching {
                wv.setRendererPriorityPolicy(WebView.RENDERER_PRIORITY_IMPORTANT, false)
            }
        }
        try {
            WebViewCompat.setProfile(wv, uuid)
            if (WebViewCompat.getProfile(wv).name != uuid) {
                runCatching { wv.destroy() }
                completion(
                    AccountSessionLanguage.text(
                        "Android WebView Profile 核对不匹配，已阻止加载",
                        "Android WebView profile verification failed",
                    ),
                )
                return
            }
        } catch (t: Throwable) {
            runCatching { wv.destroy() }
            completion(t.message ?: "hidden session profile error")
            return
        }
        (wv.context as? MutableContextWrapper)?.baseContext = activity
        wv.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            databaseEnabled = true
            mediaPlaybackRequiresUserGesture = false
            userAgentString = userAgentString
                .replace("; wv)", ")")
                .replace(Regex("""Version/\d+(?:\.\d+)*\s+"""), "")
        }
        if (!initScript.isNullOrBlank() &&
            WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)
        ) {
            runCatching {
                WebViewCompat.addDocumentStartJavaScript(wv, initScript, setOf("*"))
            }
        }
        wv.webViewClient = object : WebViewClient() {
            override fun onPageStarted(view: WebView, url: String?, favicon: Bitmap?) {
                if (!initScript.isNullOrBlank() &&
                    !WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)
                ) {
                    runCatching { view.evaluateJavascript(initScript, null) }
                }
            }

            override fun onPageFinished(view: WebView, url: String?) {
                finishLoad(uuid, null)
            }

            override fun onReceivedError(
                view: WebView,
                request: WebResourceRequest,
                error: WebResourceError,
            ) {
                if (request.isForMainFrame) finishLoad(uuid, null)
            }

            override fun onRenderProcessGone(
                view: WebView,
                detail: RenderProcessGoneDetail,
            ): Boolean {
                if (views[uuid] === view) views.remove(uuid)
                finishLoad(
                    uuid,
                    AccountSessionLanguage.text(
                        "隐藏会话页面已被系统回收，请重新打开",
                        "Hidden session page was reclaimed by the system. Please reopen.",
                    ),
                )
                runCatching { (view.parent as? ViewGroup)?.removeView(view) }
                runCatching { view.destroy() }
                return true
            }
        }
        wv.isFocusable = false
        wv.isFocusableInTouchMode = false
        val root = activity.window?.decorView as? ViewGroup
        if (root != null) {
            val params = FrameLayout.LayoutParams(1080, 2340)
            params.leftMargin = -1200
            wv.layoutParams = params
            wv.alpha = 0.01f
            root.addView(wv, 0)
        }
        views[uuid] = wv
        loadWaiters.getOrPut(uuid) { mutableListOf() }.add(completion)
        scheduleWatchdog(uuid)
        wv.loadUrl(entryUrl)
    }

    fun close(uuid: String) {
        val wv = views.remove(uuid) ?: return
        finishLoad(
            uuid,
            AccountSessionLanguage.text("隐藏会话已关闭", "Hidden session closed"),
        )
        runCatching { wv.stopLoading() }
        runCatching { (wv.parent as? ViewGroup)?.removeView(wv) }
        runCatching { wv.destroy() }
    }

    private fun scheduleWatchdog(uuid: String) {
        handler.postDelayed({ finishLoad(uuid, null) }, 45_000L)
    }

    private fun finishLoad(uuid: String, error: String?) {
        val waiters = loadWaiters.remove(uuid) ?: return
        for (waiter in waiters) waiter(error)
    }
}
