package com.web2md

/**
 * Conversion options for [Web2Md] calls and [Page].
 *
 * A configuration owns a native handle, so it should be closed when it is no
 * longer needed — Kotlin's `use` block does that automatically:
 *
 * ```kotlin
 * Config().use { config ->
 *     val markdown = Web2Md.convertUrl("https://example.com", config.enableJs(false))
 * }
 * ```
 *
 * Every setter returns the same instance, so options can be chained.
 */
class Config : AutoCloseable {

    private var handle: Long = Web2Md.callNative { Web2Md.configCreateNative() }
    private var closed: Boolean = false

    /** Native handle. Throws [IllegalStateException] once [close] has been called. */
    internal val nativeHandle: Long
        get() {
            check(!closed) { "Config is closed" }
            return handle
        }

    /** Enable or disable JavaScript execution. On by default. */
    fun enableJs(enabled: Boolean): Config = apply {
        val handle = nativeHandle
        Web2Md.callNative { Web2Md.configSetEnableJsNative(handle, enabled) }
    }

    /** Keep `<img>` tags in the Markdown output. Off by default. */
    fun withImages(enabled: Boolean): Config = apply {
        val handle = nativeHandle
        Web2Md.callNative { Web2Md.configSetWithImagesNative(handle, enabled) }
    }

    /** Capture the DOM immediately instead of waiting for it to stabilise. */
    fun renderNow(enabled: Boolean): Config = apply {
        val handle = nativeHandle
        Web2Md.callNative { Web2Md.configSetRenderNowNative(handle, enabled) }
    }

    /** Fetch and execute external `<script src="...">` references. */
    fun fetchExternalScripts(enabled: Boolean): Config = apply {
        val handle = nativeHandle
        Web2Md.callNative { Web2Md.configSetFetchExternalScriptsNative(handle, enabled) }
    }

    /** Maximum time (in seconds) to wait for the page to stabilise. */
    fun renderTimeoutSeconds(seconds: Long): Config = apply {
        val handle = nativeHandle
        Web2Md.callNative { Web2Md.configSetRenderTimeoutSecNative(handle, seconds) }
    }

    /** Stability quiet period, in milliseconds. */
    fun quietPeriodMillis(millis: Long): Config = apply {
        val handle = nativeHandle
        Web2Md.callNative { Web2Md.configSetQuietPeriodMsNative(handle, millis) }
    }

    /** Set the user-agent string used for HTTP requests. */
    fun userAgent(userAgent: String): Config = apply {
        val handle = nativeHandle
        Web2Md.callNative { Web2Md.configSetUserAgentNative(handle, userAgent) }
    }

    /** Restore the HTTP client's default user-agent string. */
    fun clearUserAgent(): Config = apply {
        val handle = nativeHandle
        Web2Md.callNative { Web2Md.configClearUserAgentNative(handle) }
    }

    /** Inject an inline JavaScript snippet before the page executes. */
    fun injectCode(code: String): Config = apply {
        val handle = nativeHandle
        Web2Md.callNative { Web2Md.configAddInjectCodeNative(handle, code) }
    }

    /** Inject a JavaScript file before the page executes. */
    fun injectScript(path: String): Config = apply {
        val handle = nativeHandle
        Web2Md.callNative { Web2Md.configAddInjectScriptNative(handle, path) }
    }

    /** Release the native handle. Safe to call more than once. */
    override fun close() {
        if (closed) return
        closed = true
        val old = handle
        handle = 0L
        Web2Md.callNative { Web2Md.configDestroyNative(old) }
    }
}
