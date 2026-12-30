package com.web2md.smoke

import com.web2md.Config
import com.web2md.Page
import com.web2md.Web2Md
import com.web2md.Web2MdException

/**
 * Host-side smoke test for the Kotlin wrapper in `android/web2md`.
 *
 * It uses the same public API an Android app uses, but runs on a plain JVM
 * against the host build of `libweb2md.so`. See `run.sh`.
 */

private var failures = 0

private fun check(condition: Boolean, message: String) {
    if (condition) {
        println("ok: $message")
    } else {
        println("FAIL: $message")
        failures++
    }
}

fun main() {
    println("web2md version: ${Web2Md.version}")
    check(Web2Md.version.isNotEmpty(), "Web2Md.version is not empty")

    // The Android resolver entry points are also present in the host JVM
    // build. The Java smoke test performs a real InetAddress-backed fetch.
    Web2Md.useAndroidDns()
    Web2Md.useDefaultDns()
    check(true, "Android DNS resolver can be enabled and reset")

    val markdown = Web2Md.htmlToMarkdown("<html><body><h1>Hello</h1><p>world</p></body></html>")
    check(markdown.contains("Hello"), "htmlToMarkdown converts HTML")
    println("markdown: $markdown")

    val unicode = Web2Md.htmlToMarkdown("<html><body><p>日本語 😀 café</p></body></html>")
    check(
        unicode.contains("日本語") && unicode.contains("😀") && unicode.contains("café"),
        "non-ASCII text survives the JNI round trip",
    )
    println("unicode: $unicode")

    Config().use { config ->
        config
            .enableJs(false)
            .withImages(false)
            .renderNow(false)
            .fetchExternalScripts(false)
            .renderTimeoutSeconds(5)
            .quietPeriodMillis(10)
            .userAgent("curl")
            .clearUserAgent()
            .injectCode("var injected = 1;")

        val converted = Web2Md.convertHtml(
            "<html><body><h2>Title</h2><p>Body</p></body></html>",
            "https://example.com",
            config,
        )
        check(converted.contains("Title"), "convertHtml converts HTML")
        println("converted: $converted")

        val fetched = runCatching { Web2Md.fetchHtml("http://127.0.0.1:1/unreachable", config) }
        check(fetched.isFailure, "fetchHtml fails for an unreachable host")

        val threw = runCatching { Web2Md.convertUrl("http://127.0.0.1:1/unreachable", config) }
            .exceptionOrNull()
        check(threw is Web2MdException, "convertUrl throws Web2MdException: $threw")
        println("expected error: ${threw?.message}")
    }

    Config().use { config ->
        config.enableJs(true).renderTimeoutSeconds(5).quietPeriodMillis(10)

        Page.fromHtml(
            "https://example.com",
            "<html><body><h1>Page body</h1><script>var x = 1 + 1;</script></body></html>",
            config,
        ).use { page ->
            check(page.id.isNotEmpty(), "page has an id")
            check(page.url == "https://example.com", "page url is preserved")
            check(page.state == Page.State.FETCHING, "a new page is FETCHING")

            page.render()
            check(page.state == Page.State.STABLE, "a rendered page is STABLE")
            check(page.markdown.contains("Page body"), "page.markdown contains the content")
            println("page markdown: ${page.markdown}")

            check(page.eval("x") == "2", "eval sees the inline script")
            page.execute("var y = 41;")
            check(page.eval("y + 1") == "42", "execute/eval round trip")
            check(page.html.isNotEmpty(), "page.html is available")
            check(page.errors.isEmpty(), "no page errors: ${page.errors}")
        }
    }

    // A page created on one thread must be usable from another, because every
    // native call goes through the same worker thread (the native engine keeps
    // a !Send JavaScript context inside a page).
    val sharedPage = Page.fromHtml(
        "https://example.com",
        "<html><body><p>shared</p></body></html>",
        Config().enableJs(false),
    )
    var fromOtherThread: String? = null
    val other = Thread { fromOtherThread = sharedPage.markdown }
    other.start()
    other.join()
    check(
        fromOtherThread?.contains("shared") == true,
        "page usable from another thread: $fromOtherThread",
    )
    sharedPage.close()

    // A closed configuration must be rejected by the wrapper.
    val closedConfig = Config()
    closedConfig.close()
    check(
        runCatching { Web2Md.convertUrl("https://example.com", closedConfig) }.isFailure,
        "using a closed Config throws",
    )

    // A closed page must be rejected by the wrapper.
    val closedPage = Page.fromHtml(
        "https://example.com",
        "<html><body><p>hi</p></body></html>",
        Config().enableJs(false),
    )
    closedPage.close()
    check(runCatching { closedPage.markdown }.isFailure, "using a closed Page throws")

    // A native failure must surface as Web2MdException.
    val nativeFailure = runCatching { Web2Md.pageMarkdownNative(0L) }.exceptionOrNull()
    check(nativeFailure is Web2MdException, "native failure throws Web2MdException: $nativeFailure")

    if (failures != 0) {
        println("$failures check(s) failed")
        kotlin.system.exitProcess(1)
    }
    println("ALL KOTLIN WRAPPER CHECKS PASSED")
}
