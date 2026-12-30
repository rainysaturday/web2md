package com.web2md;

import java.io.IOException;
import java.net.ServerSocket;
import java.net.Socket;
import java.nio.charset.StandardCharsets;

/**
 * Host-side smoke test for the JNI bindings in `src/jni.rs`.
 *
 * <p>This class deliberately mirrors the Kotlin wrapper in {@code android/web2md}
 * — same package, same class name and the same native method names — so that the
 * JVM can resolve the exported {@code Java_com_web2md_Web2Md_*} symbols from
 * {@code libweb2md.so} exactly the way an Android app would.
 *
 * <p>It is a plain Java program (no Android runtime needed): build the native
 * library for the host, compile this file, and run it with
 * {@code -Djava.library.path=<dir containing libweb2md.so>}. See {@code run.sh}.
 */
public final class Web2Md {

    static {
        System.loadLibrary("web2md");
    }

    private Web2Md() {
    }

    // --- one-shot conversion -------------------------------------------------

    private native String versionNative();

    private native String htmlToMarkdownNative(String html, boolean withImages);

    private native String convertUrlNative(String url, long config);

    private native String convertHtmlNative(String html, String url, long config);

    private native String fetchHtmlNative(String url, long config);

    private native void useAndroidDnsNative();

    private native void useDefaultDnsNative();

    // --- configuration -------------------------------------------------------

    private native long configCreateNative();

    private native void configDestroyNative(long handle);

    private native void configSetEnableJsNative(long handle, boolean enabled);

    private native void configSetWithImagesNative(long handle, boolean enabled);

    private native void configSetRenderNowNative(long handle, boolean enabled);

    private native void configSetFetchExternalScriptsNative(long handle, boolean enabled);

    private native void configSetRenderTimeoutSecNative(long handle, long seconds);

    private native void configSetQuietPeriodMsNative(long handle, long millis);

    private native void configSetUserAgentNative(long handle, String userAgent);

    private native void configClearUserAgentNative(long handle);

    private native void configAddInjectCodeNative(long handle, String code);

    private native void configAddInjectScriptNative(long handle, String path);

    // --- pages ---------------------------------------------------------------

    private native long pageOpenNative(String url, long config);

    private native long pageOpenFromHtmlNative(String url, String html, long config);

    private native void pageFreeNative(long handle);

    private native int pageRenderNative(long handle);

    private native String pageRenderNowNative(long handle);

    private native String pageMarkdownNative(long handle);

    private native String pageHtmlNative(long handle);

    private native String pageEvalNative(long handle, String script);

    private native int pageExecuteNative(long handle, String script);

    private native String pageIdNative(long handle);

    private native String pageUrlNative(long handle);

    private native int pageStateNative(long handle);

    private native String pageErrorsNative(long handle);

    private static void check(boolean condition, String message) {
        if (!condition) {
            throw new AssertionError(message);
        }
    }

    private static Thread serveOne(ServerSocket server, String body) {
        Thread responder = new Thread(() -> {
            // A resolver may return both IPv4 and IPv6 addresses and the HTTP
            // client may try more than one. Answer speculative connections as
            // well instead of letting the test fail intermittently.
            while (!server.isClosed()) {
                try (Socket socket = server.accept()) {
                    try {
                        socket.setSoTimeout(5000);
                        // Consume the request headers before responding. This
                        // avoids closing a connection while the client is still
                        // writing its request on a busy JVM.
                        socket.getInputStream().read(new byte[2048]);
                        byte[] content = body.getBytes(StandardCharsets.UTF_8);
                        String headers = "HTTP/1.1 200 OK\r\nContent-Length: " + content.length
                                + "\r\nConnection: close\r\n\r\n";
                        socket.getOutputStream().write(headers.getBytes(StandardCharsets.US_ASCII));
                        socket.getOutputStream().write(content);
                        socket.getOutputStream().flush();
                        // Keep listening: the client may try another address
                        // even after one speculative connection succeeds.
                    } catch (IOException ignored) {
                        // The client closed a speculative connection; accept
                        // another one.
                    }
                } catch (IOException error) {
                    if (server.isClosed()) {
                        break;
                    }
                    throw new RuntimeException(error);
                }
            }
        });
        responder.start();
        return responder;
    }

    public static void main(String[] args) throws Exception {
        Web2Md api = new Web2Md();

        String version = api.versionNative();
        check(version != null && !version.isEmpty(), "versionNative returned nothing");
        System.out.println("versionNative        -> " + version);

        String markdown = api.htmlToMarkdownNative(
                "<html><body><h1>Hello</h1><p>world</p></body></html>", false);
        check(markdown != null && markdown.contains("Hello"),
                "htmlToMarkdownNative failed: " + markdown);
        System.out.println("htmlToMarkdownNative -> " + markdown.replace('\n', ' '));

        String unicode = api.htmlToMarkdownNative(
                "<html><body><p>日本語 😀 café</p></body></html>", false);
        check(unicode != null && unicode.contains("日本語") && unicode.contains("😀")
                        && unicode.contains("café"),
                "non-ASCII text was mangled: " + unicode);
        StringBuilder codePoints = new StringBuilder();
        unicode.codePoints().forEach(cp -> codePoints.append(String.format("%04X ", cp)));
        System.out.println("unicode round trip   -> " + unicode.replace('\n', ' '));
        System.out.println("unicode code points  -> " + codePoints);

        long config = api.configCreateNative();
        check(config != 0, "configCreateNative returned a null handle");
        api.configSetEnableJsNative(config, false);
        api.configSetWithImagesNative(config, false);
        api.configSetRenderNowNative(config, false);
        api.configSetFetchExternalScriptsNative(config, false);
        api.configSetRenderTimeoutSecNative(config, 5);
        api.configSetQuietPeriodMsNative(config, 10);
        api.configSetUserAgentNative(config, "curl");
        api.configClearUserAgentNative(config);
        api.configAddInjectCodeNative(config, "var injected = 1;");
        api.configDestroyNative(config);
        System.out.println("config lifecycle     -> ok");

        long readOnly = api.configCreateNative();
        api.configSetEnableJsNative(readOnly, false);
        String converted = api.convertHtmlNative(
                "<html><body><h2>Title</h2><p>Body</p></body></html>",
                "https://example.com", readOnly);
        check(converted != null && converted.contains("Title"),
                "convertHtmlNative failed: " + converted);
        System.out.println("convertHtmlNative    -> " + converted.replace('\n', ' '));

        boolean threw = false;
        try {
            api.convertUrlNative("http://127.0.0.1:1/unreachable", readOnly);
        } catch (RuntimeException expected) {
            threw = true;
            System.out.println("convertUrl error     -> " + expected.getMessage());
        }
        check(threw, "convertUrlNative should have thrown for an unreachable host");

        // Exercise the Android resolver through the same JNI path on a host
        // JVM. InetAddress is available in both environments; the local server
        // makes the test independent of external DNS and internet access.
        boolean androidDnsEnabled = false;
        try (ServerSocket server = new ServerSocket(0)) {
            Thread responder = serveOne(server, "android dns ok");
            try {
                api.useAndroidDnsNative();
                androidDnsEnabled = true;
                String fetched = api.fetchHtmlNative(
                        "http://localhost:" + server.getLocalPort() + "/", readOnly);
                check(fetched != null && fetched.contains("android dns ok"),
                        "Android DNS resolver did not fetch the local page: " + fetched);
                System.out.println("Android DNS resolver -> ok");
            } finally {
                if (androidDnsEnabled) {
                    api.useDefaultDnsNative();
                }
                server.close();
                responder.join(5000);
            }
        }
        api.configDestroyNative(readOnly);

        long pageConfig = api.configCreateNative();
        api.configSetEnableJsNative(pageConfig, true);
        api.configSetRenderTimeoutSecNative(pageConfig, 5);
        api.configSetQuietPeriodMsNative(pageConfig, 10);

        long page = api.pageOpenFromHtmlNative(
                "https://example.com",
                "<html><head><title>Hello</title></head><body>"
                        + "<h1>Page body</h1><p>text</p>"
                        + "<script>var x = 1;</script>"
                        + "</body></html>",
                pageConfig);
        check(page != 0, "pageOpenFromHtmlNative returned a null handle");
        check(api.pageIdNative(page) != null, "pageIdNative returned null");
        check("https://example.com".equals(api.pageUrlNative(page)), "pageUrlNative mismatch");
        check(api.pageStateNative(page) >= 0, "pageStateNative failed");

        api.pageRenderNative(page);
        check(api.pageStateNative(page) == 3, "page is not stable after render");

        String pageMarkdown = api.pageMarkdownNative(page);
        check(pageMarkdown != null && pageMarkdown.contains("Page body"),
                "pageMarkdownNative failed: " + pageMarkdown);
        System.out.println("pageMarkdownNative   -> " + pageMarkdown.replace('\n', ' '));

        String rendered = api.pageRenderNowNative(page);
        check(rendered != null && !rendered.isEmpty(), "pageRenderNowNative returned nothing");

        String sum = api.pageEvalNative(page, "1 + 1");
        check("2".equals(sum), "pageEvalNative(1 + 1) returned: " + sum);
        System.out.println("pageEvalNative       -> 1 + 1 = " + sum);

        int executed = api.pageExecuteNative(page, "var stored = 41;");
        check(executed == 0, "pageExecuteNative failed");
        String stored = api.pageEvalNative(page, "stored + 1");
        check("42".equals(stored), "pageExecute/pageEval round trip failed: " + stored);
        System.out.println("pageExecute/pageEval -> stored + 1 = " + stored);

        check(api.pageHtmlNative(page) != null, "pageHtmlNative returned null");
        check(api.pageErrorsNative(page) != null, "pageErrorsNative returned null");

        api.pageFreeNative(page);
        api.configDestroyNative(pageConfig);
        System.out.println("page lifecycle       -> ok");

        threw = false;
        try {
            api.pageMarkdownNative(0);
        } catch (RuntimeException expected) {
            threw = true;
            System.out.println("null handle error    -> " + expected.getMessage());
        }
        check(threw, "pageMarkdownNative(0) should have thrown");

        System.out.println("ALL JVM JNI CHECKS PASSED");
    }
}
