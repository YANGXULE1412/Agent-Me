package com.yangxule1707.accountmanager

import android.app.ActivityManager
import android.content.ComponentCallbacks2
import android.content.Context
import android.content.MutableContextWrapper
import android.content.res.Configuration
import android.graphics.Bitmap
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.webkit.WebViewCompat

internal object RecentAccountPages : ComponentCallbacks2 {
    private const val MAX_ACCOUNT_PAGES = 2
    private const val IDLE_TIMEOUT_MS = 120_000L
    private data class Entry(
        val view: WebView,
        val expiresAt: Long,
        val initScript: String?,
        val proxyUrl: String?,
    )

    private val pages = linkedMapOf<Pair<String, String>, Entry>()
    private val handler = Handler(Looper.getMainLooper())
    private val expire = Runnable { trim(MAX_ACCOUNT_PAGES) }
    private var memoryManager: ActivityManager? = null

    private val parkedClient = object : WebViewClient() {
        override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest) =
            request.isForMainFrame

        override fun onPageStarted(view: WebView, url: String?, favicon: Bitmap?) = discardView(view)

        override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
            discardView(view)
            return true
        }
    }

    private fun pageBudget(context: Context): Int {
        val app = context.applicationContext
        val manager = memoryManager ?: app.getSystemService(ActivityManager::class.java).also {
            memoryManager = it
            app.registerComponentCallbacks(this)
        }
        if (manager.isLowRamDevice) return 0
        val info = ActivityManager.MemoryInfo().also(manager::getMemoryInfo)
        return when {
            info.lowMemory || info.availMem <= info.threshold -> 0
            info.availMem - info.threshold < 512L * 1024 * 1024 -> 1
            else -> MAX_ACCOUNT_PAGES
        }
    }

    private fun isReusable(view: WebView, spec: AndroidAccountSessionSpec): Boolean {
        // A requested invite must navigate even when this account already has a warm chat.
        if (spec.providerId == "muse" && spec.entryUrl != "https://muse.ai/") return false
        val uri = view.url?.let(Uri::parse) ?: return false
        val entryHost = Uri.parse(spec.entryUrl).host ?: return false
        return AccountSessionCoordinator.hostMatchesAllowed(uri, listOf(entryHost)) &&
            AccountSessionCoordinator.hostMatchesAllowed(uri, spec.allowedHosts) &&
            runCatching { WebViewCompat.getProfile(view).name == spec.uuid }.getOrDefault(false)
    }

    private fun normalizedProxyUrl(raw: String?): String? =
        raw?.trim()?.ifEmpty { null }

    fun take(context: Context, spec: AndroidAccountSessionSpec): WebView? {
        val budget = pageBudget(context)
        if (budget == 0) {
            trim(0)
            return null
        }
        trim(MAX_ACCOUNT_PAGES)
        val entry = pages.remove(spec.providerId to spec.uuid)
        trim(budget - 1)
        val view = entry?.view ?: return null
        // Document-start scripts and effective proxy routes bind at page entry time.
        if (spec.isColdStart ||
            entry.initScript != spec.timezoneInitScript ||
            entry.proxyUrl != normalizedProxyUrl(spec.proxyUrl) ||
            !isReusable(view, spec)
        ) {
            view.destroy()
            return null
        }
        return view
    }

    fun park(view: WebView, spec: AndroidAccountSessionSpec) {
        val budget = pageBudget(view.context)
        if (budget == 0) {
            trim(0)
            view.destroy()
            return
        }
        if (!isReusable(view, spec)) {
            view.destroy()
            return
        }
        view.webViewClient = parkedClient
        view.onPause()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            view.setRendererPriorityPolicy(WebView.RENDERER_PRIORITY_WAIVED, true)
        }
        val context = view.context as MutableContextWrapper
        context.baseContext = context.applicationContext
        val key = spec.providerId to spec.uuid
        pages.remove(key)?.view?.destroy()
        pages[key] = Entry(
            view,
            SystemClock.elapsedRealtime() + IDLE_TIMEOUT_MS,
            spec.timezoneInitScript,
            normalizedProxyUrl(spec.proxyUrl),
        )
        trim(budget)
    }

    fun discardProfile(uuid: String) {
        pages.keys.filter { it.second == uuid }.forEach { pages.remove(it)?.view?.destroy() }
    }

    private fun discardView(view: WebView) {
        val key = pages.entries.firstOrNull { it.value.view === view }?.key ?: return
        pages.remove(key)
        view.destroy()
    }

    private fun trim(limit: Int) {
        handler.removeCallbacks(expire)
        while (pages.isNotEmpty()) {
            val first = pages.entries.first()
            val remaining = first.value.expiresAt - SystemClock.elapsedRealtime()
            if (pages.size <= limit && remaining > 0) {
                handler.postDelayed(expire, remaining)
                return
            }
            pages.remove(first.key)
            first.value.view.destroy()
        }
    }

    override fun onTrimMemory(level: Int) {
        if (level >= ComponentCallbacks2.TRIM_MEMORY_RUNNING_LOW) trim(0)
        else if (level >= ComponentCallbacks2.TRIM_MEMORY_RUNNING_MODERATE) trim(1)
    }

    override fun onLowMemory() = trim(0)
    override fun onConfigurationChanged(newConfig: Configuration) = trim(0)
}
