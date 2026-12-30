package com.web2md

/**
 * A stateful page with its own JavaScript context and DOM.
 *
 * Unlike the one-shot [Web2Md.convertUrl] call, a [Page] is fetched (or created
 * from HTML) once and can then be re-rendered, scripted and inspected
 * repeatedly without downloading the document again:
 *
 * ```kotlin
 * Page.fromHtml("https://example.com", html, Config()).use { page ->
 *     page.render()
 *     println(page.markdown)
 *     println(page.eval("document.body.children.length"))
 * }
 * ```
 *
 * A page is single-use at a time: while one thread renders it, calls from
 * other threads fail with [Web2MdException] rather than blocking.
 */
class Page private constructor(private var handle: Long) : AutoCloseable {

    /** Lifecycle state of the page, as reported by the native engine. */
    enum class State(val code: Int) {
        FETCHING(0),
        PARSING(1),
        RENDERING(2),
        STABLE(3),
        ERROR(4);

        companion object {
            fun fromCode(code: Int): State =
                values().firstOrNull { it.code == code }
                    ?: throw IllegalStateException("unknown page state code: $code")
        }
    }

    companion object {

        /** Open a page by URL. The document is fetched from the network. */
        fun open(url: String, config: Config): Page {
            val handle = config.nativeHandle
            return Page(Web2Md.callNative { Web2Md.pageOpenNative(url, handle) })
        }

        /** Open a page from HTML that is already in memory. */
        fun fromHtml(url: String, html: String, config: Config): Page {
            val handle = config.nativeHandle
            return Page(Web2Md.callNative { Web2Md.pageOpenFromHtmlNative(url, html, handle) })
        }
    }

    private fun handleOrThrow(): Long {
        check(handle != 0L) { "Page is closed" }
        return handle
    }

    /** Unique identifier of the page. */
    val id: String
        get() {
            val handle = handleOrThrow()
            return Web2Md.callNative { Web2Md.pageIdNative(handle) }
        }

    /** URL the page was opened with. */
    val url: String
        get() {
            val handle = handleOrThrow()
            return Web2Md.callNative { Web2Md.pageUrlNative(handle) }
        }

    /** Current HTML of the page (after the DOM bridge applied script changes). */
    val html: String
        get() {
            val handle = handleOrThrow()
            return Web2Md.callNative { Web2Md.pageHtmlNative(handle) }
        }

    /** The page rendered as Markdown. */
    val markdown: String
        get() {
            val handle = handleOrThrow()
            return Web2Md.callNative { Web2Md.pageMarkdownNative(handle) }
        }

    /** Lifecycle state of the page. */
    val state: State
        get() {
            val handle = handleOrThrow()
            return State.fromCode(Web2Md.callNative { Web2Md.pageStateNative(handle) })
        }

    /** Errors collected while rendering, one per line. Empty when there are none. */
    val errors: String
        get() {
            val handle = handleOrThrow()
            return Web2Md.callNative { Web2Md.pageErrorsNative(handle) }
        }

    /** Run the render lifecycle: scripts, timers, then wait for stabilisation. */
    fun render(): Page = apply {
        val handle = handleOrThrow()
        Web2Md.callNative { Web2Md.pageRenderNative(handle) }
    }

    /** Capture the current DOM immediately, without waiting for stabilisation. */
    fun renderNow(): String {
        val handle = handleOrThrow()
        return Web2Md.callNative { Web2Md.pageRenderNowNative(handle) }
    }

    /** Evaluate a JavaScript expression in the page's context. */
    fun eval(script: String): String {
        val handle = handleOrThrow()
        return Web2Md.callNative { Web2Md.pageEvalNative(handle, script) }
    }

    /** Execute a JavaScript statement in the page's context. */
    fun execute(script: String) {
        val handle = handleOrThrow()
        Web2Md.callNative { Web2Md.pageExecuteNative(handle, script) }
    }

    /** Release the native handle and the page's JavaScript context. */
    override fun close() {
        if (handle == 0L) return
        val old = handle
        handle = 0L
        Web2Md.callNative { Web2Md.pageFreeNative(old) }
    }
}
