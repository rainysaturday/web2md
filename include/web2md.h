/*
 * web2md C ABI
 * ============
 *
 * Public header for the C ABI exported by `libweb2md.so` (built with
 * `--no-default-features --features ffi,js`).
 *
 * The ABI is intentionally small and stable:
 *
 *   * Handles are opaque pointers. Create them with `web2md_config_new` /
 *     `web2md_page_open`, release them with the matching `*_free` function.
 *   * Every `char *` returned by this header is owned by the caller and must
 *     be released with `web2md_string_free`. `web2md_version` and
 *     `web2md_last_error` return borrowed pointers that must NOT be freed.
 *   * A function that can fail returns `NULL` (pointers) or `-1` (ints) and
 *     records a message; read it with `web2md_last_error` and clear it with
 *     `web2md_clear_error`. The message is per-thread and stays valid until
 *     the next call on the same thread.
 *   * All calls are blocking: the async core is driven by a shared runtime.
 *
 * The page (`Web2MdPage`) functions are only exported when the library is
 * built with the `js` cargo feature.
 *
 * See `docs/android-integration.md` for the Kotlin / Android integration.
 */

#ifndef WEB2MD_H
#define WEB2MD_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Version of this ABI. */
#define WEB2MD_ABI_VERSION 1

typedef struct Web2MdConfig Web2MdConfig;
typedef struct Web2MdPage Web2MdPage;

/* ------------------------------------------------------------------ */
/* Library metadata                                                    */
/* ------------------------------------------------------------------ */

/* Crate version, e.g. "0.1.0". Borrowed pointer, never freed. */
const char *web2md_version(void);

/* ABI version (WEB2MD_ABI_VERSION). */
int web2md_abi_version(void);

/* ------------------------------------------------------------------ */
/* Errors                                                              */
/* ------------------------------------------------------------------ */

/* Last error recorded on the calling thread, or NULL. Borrowed pointer. */
const char *web2md_last_error(void);

/* Clear the error recorded on the calling thread. */
void web2md_clear_error(void);

/* ------------------------------------------------------------------ */
/* Strings                                                             */
/* ------------------------------------------------------------------ */

/* Free a string returned by this header. NULL is a no-op. */
void web2md_string_free(char *string);

/* ------------------------------------------------------------------ */
/* Configuration                                                       */
/* ------------------------------------------------------------------ */

/* Create a configuration with the default options. */
Web2MdConfig *web2md_config_new(void);

/* Release a configuration. NULL is a no-op. */
void web2md_config_free(Web2MdConfig *config);

/* Every setter returns 0 on success and -1 on failure. */
int web2md_config_set_enable_js(Web2MdConfig *config, int enabled);
int web2md_config_set_with_images(Web2MdConfig *config, int enabled);
int web2md_config_set_render_now(Web2MdConfig *config, int enabled);
int web2md_config_set_fetch_external_scripts(Web2MdConfig *config, int enabled);
int web2md_config_set_render_timeout_secs(Web2MdConfig *config, uint64_t seconds);
int web2md_config_set_quiet_period_ms(Web2MdConfig *config, uint64_t millis);
int web2md_config_set_user_agent(Web2MdConfig *config, const char *user_agent);
int web2md_config_clear_user_agent(Web2MdConfig *config);
int web2md_config_add_inject_code(Web2MdConfig *config, const char *code);
int web2md_config_add_inject_script(Web2MdConfig *config, const char *path);

/* Resolve a user-agent preset ("firefox", "chrome", ...) or return the input
 * unchanged. Returns an owned string. */
char *web2md_resolve_user_agent(const char *spec);

/* List the built-in presets as "name<TAB>user-agent" lines. Owned string. */
char *web2md_user_agent_presets(void);

/* ------------------------------------------------------------------ */
/* One-shot conversion                                                 */
/* ------------------------------------------------------------------ */

/* Convert HTML that is already in memory. Owned string. */
char *web2md_html_to_markdown(const char *html, int with_images);

/* Fetch a URL and convert it. Owned string, NULL on failure. */
char *web2md_convert_url(const char *url, Web2MdConfig *config);

/* Convert HTML that is already in memory, optionally rendering it first.
 * `url` resolves relative <script src> references. Owned string. */
char *web2md_convert_html(const char *html, const char *url, Web2MdConfig *config);

/* Download a page without converting it. Owned string, NULL on failure. */
char *web2md_fetch_html(const char *url, Web2MdConfig *config);

/* ------------------------------------------------------------------ */
/* Stateful pages (require the `js` cargo feature)                     */
/* ------------------------------------------------------------------ */

/* Open a page. If `html` is NULL or empty the page is fetched from `url`.
 * Returns NULL on failure. */
Web2MdPage *web2md_page_open(const char *url, const char *html, Web2MdConfig *config);

/* Open a page from HTML that is already in memory. */
Web2MdPage *web2md_page_open_from_html(const char *url, const char *html,
                                       Web2MdConfig *config);

/* Release a page and its JavaScript context. NULL is a no-op. */
void web2md_page_free(Web2MdPage *page);

/* Run the render lifecycle. Returns 0 on success, -1 on failure. */
int web2md_page_render(Web2MdPage *page);

/* Capture the DOM immediately. Owned string. */
char *web2md_page_render_now(Web2MdPage *page);

/* The page as Markdown / HTML. Owned strings. */
char *web2md_page_markdown(Web2MdPage *page);
char *web2md_page_html(Web2MdPage *page);

/* Evaluate a JavaScript expression. Owned string. */
char *web2md_page_eval(Web2MdPage *page, const char *script);

/* Execute a JavaScript statement. Returns 0 on success, -1 on failure. */
int web2md_page_execute(Web2MdPage *page, const char *script);

/* Page metadata. Owned strings. */
char *web2md_page_id(Web2MdPage *page);
char *web2md_page_url(Web2MdPage *page);

/* Lifecycle state: 0 fetching, 1 parsing, 2 rendering, 3 stable, 4 error.
 * Returns -1 on failure. */
int web2md_page_state(Web2MdPage *page);

/* Errors collected while rendering, one per line. Owned string. */
char *web2md_page_errors(Web2MdPage *page);

#ifdef __cplusplus
} /* extern "C" */
#endif

#endif /* WEB2MD_H */
