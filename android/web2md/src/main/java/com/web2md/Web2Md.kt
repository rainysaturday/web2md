package com.web2md

/**
 * Entry point for the native `web2md` engine.
 *
 * The native library is loaded when this object is first used, so no explicit
 * `System.loadLibrary` call is needed:
 *
 * ```kotlin
 * Web2Md.convertUrl("https://example.com", Config().enableJs(false))
 * ```
 *
 * The native methods declared at the bottom of this class are the JNI entry
 * points (`Java_com_web2md_Web2Md_*`). They are public only so that [Config]
 * and [Page] can call them; use the typed wrappers instead of calling them
 * directly.
 */
object Web2Md {

    init {
        System.loadLibrary("web2md")
    }

    /**
     * Runs [block] on the dedicated native worker thread.
     *
     * See [NativeExecutor] for why every native call goes through it.
     */
    internal fun <T> callNative(block: () -> T): T = NativeExecutor.call(block)

    /** Version of the native `web2md` library, for example `"0.1.0"`. */
    val version: String
        get() = NativeExecutor.call { versionNative() }

    /**
     * Convert HTML that is already in memory to Markdown.
     *
     * This performs no network access and does not execute JavaScript.
     */
    fun htmlToMarkdown(html: String, withImages: Boolean = false): String =
        NativeExecutor.call { htmlToMarkdownNative(html, withImages) }

    /** Fetch [url] and convert the page to Markdown. */
    fun convertUrl(url: String, config: Config): String {
        val handle = config.nativeHandle
        return NativeExecutor.call { convertUrlNative(url, handle) }
    }

    /**
     * Convert HTML that is already in memory.
     *
     * [url] is used to resolve relative `<script src>` references. When
     * [Config.enableJs] is on, the page is rendered first.
     */
    fun convertHtml(html: String, url: String, config: Config): String {
        val handle = config.nativeHandle
        return NativeExecutor.call { convertHtmlNative(html, url, handle) }
    }

    /** Download a page without converting it. */
    fun fetchHtml(url: String, config: Config): String {
        val handle = config.nativeHandle
        return NativeExecutor.call { fetchHtmlNative(url, handle) }
    }

    /**
     * Use Android's native host-name resolution for all subsequent web2md
     * network requests, including JavaScript `fetch` and external scripts.
     *
     * This is process-wide. Call it once during application startup, before
     * conversions, and call [useDefaultDns] to restore the system resolver.
     */
    fun useAndroidDns() = NativeExecutor.call { useAndroidDnsNative() }

    /** Restore the default system host-name resolver. */
    fun useDefaultDns() = NativeExecutor.call { useDefaultDnsNative() }

    // ------------------------------------------------------------------
    // Native entry points. Internal use only — see [Config] and [Page].
    // ------------------------------------------------------------------

    external fun versionNative(): String
    external fun htmlToMarkdownNative(html: String, withImages: Boolean): String
    external fun convertUrlNative(url: String, config: Long): String
    external fun convertHtmlNative(html: String, url: String, config: Long): String
    external fun fetchHtmlNative(url: String, config: Long): String

    external fun useAndroidDnsNative()
    external fun useDefaultDnsNative()

    external fun configCreateNative(): Long
    external fun configDestroyNative(handle: Long)
    external fun configSetEnableJsNative(handle: Long, enabled: Boolean)
    external fun configSetWithImagesNative(handle: Long, enabled: Boolean)
    external fun configSetRenderNowNative(handle: Long, enabled: Boolean)
    external fun configSetFetchExternalScriptsNative(handle: Long, enabled: Boolean)
    external fun configSetRenderTimeoutSecNative(handle: Long, seconds: Long)
    external fun configSetQuietPeriodMsNative(handle: Long, millis: Long)
    external fun configSetUserAgentNative(handle: Long, userAgent: String)
    external fun configClearUserAgentNative(handle: Long)
    external fun configAddInjectCodeNative(handle: Long, code: String)
    external fun configAddInjectScriptNative(handle: Long, path: String)

    external fun pageOpenNative(url: String, config: Long): Long
    external fun pageOpenFromHtmlNative(url: String, html: String, config: Long): Long
    external fun pageFreeNative(handle: Long)
    external fun pageRenderNative(handle: Long): Int
    external fun pageRenderNowNative(handle: Long): String
    external fun pageMarkdownNative(handle: Long): String
    external fun pageHtmlNative(handle: Long): String
    external fun pageEvalNative(handle: Long, script: String): String
    external fun pageExecuteNative(handle: Long, script: String): Int
    external fun pageIdNative(handle: Long): String
    external fun pageUrlNative(handle: Long): String
    external fun pageStateNative(handle: Long): Int
    external fun pageErrorsNative(handle: Long): String
}
