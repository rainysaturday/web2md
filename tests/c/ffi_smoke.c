/*
 * Smoke test for the C ABI.
 *
 * Builds against the public header (`include/web2md.h`) and links against the
 * shared library produced by cargo, proving the ABI is usable from plain C.
 *
 * Run it with: tests/c/run.sh
 */

#include <stdio.h>
#include <string.h>

#include "web2md.h"

static int failures = 0;

#define CHECK(condition, message)                                              \
    do {                                                                       \
        if (!(condition)) {                                                    \
            fprintf(stderr, "FAIL: %s (line %d)\n", message, __LINE__);        \
            failures++;                                                        \
        } else {                                                               \
            printf("ok: %s\n", message);                                       \
        }                                                                      \
    } while (0)

/* Take ownership of a string returned by the ABI. */
static char *take(char *string) {
    if (string == NULL) {
        const char *error = web2md_last_error();
        fprintf(stderr, "call failed: %s\n", error != NULL ? error : "(no message)");
        web2md_clear_error();
        return NULL;
    }
    return string;
}

int main(void) {
    printf("web2md version: %s (ABI %d)\n", web2md_version(), web2md_abi_version());
    CHECK(web2md_abi_version() == WEB2MD_ABI_VERSION, "ABI version matches the header");

    /* --- one-shot conversion ------------------------------------------- */
    char *markdown = take(web2md_html_to_markdown(
        "<html><body><h1>Hello</h1><p>world</p></body></html>", 0));
    CHECK(markdown != NULL && strstr(markdown, "Hello") != NULL,
          "web2md_html_to_markdown converts HTML");
    if (markdown != NULL) {
        printf("markdown: %s\n", markdown);
        web2md_string_free(markdown);
    }

    /* --- configuration -------------------------------------------------- */
    Web2MdConfig *config = web2md_config_new();
    CHECK(config != NULL, "web2md_config_new returns a handle");
    CHECK(web2md_config_set_enable_js(config, 0) == 0, "set_enable_js");
    CHECK(web2md_config_set_with_images(config, 0) == 0, "set_with_images");
    CHECK(web2md_config_set_render_timeout_secs(config, 5) == 0, "set_render_timeout_secs");
    CHECK(web2md_config_set_quiet_period_ms(config, 10) == 0, "set_quiet_period_ms");
    CHECK(web2md_config_set_user_agent(config, "curl") == 0, "set_user_agent");
    CHECK(web2md_config_clear_user_agent(config) == 0, "clear_user_agent");

    markdown = take(web2md_convert_html(
        "<html><body><h2>Title</h2><p>Body</p></body></html>",
        "https://example.com", config));
    CHECK(markdown != NULL && strstr(markdown, "Title") != NULL,
          "web2md_convert_html converts HTML");
    if (markdown != NULL) {
        printf("markdown: %s\n", markdown);
        web2md_string_free(markdown);
    }

    /* --- error handling -------------------------------------------------- */
    char *failed = web2md_convert_url("http://127.0.0.1:1/unreachable", config);
    CHECK(failed == NULL, "an unreachable URL returns NULL");
    const char *error = web2md_last_error();
    CHECK(error != NULL && strlen(error) > 0, "a failure records an error message");
    if (error != NULL) {
        printf("error: %s\n", error);
    }
    web2md_clear_error();
    CHECK(web2md_last_error() == NULL, "clear_error empties the error slot");

    CHECK(web2md_config_set_enable_js(NULL, 1) == -1, "a NULL handle returns -1");
    CHECK(web2md_last_error() != NULL, "a NULL handle records an error");
    web2md_clear_error();

    web2md_config_free(config);

    /* --- pages ------------------------------------------------------------ */
    config = web2md_config_new();
    CHECK(web2md_config_set_enable_js(config, 1) == 0, "enable JS for the page");
    Web2MdPage *page = web2md_page_open_from_html(
        "https://example.com",
        "<html><body><h1>Page body</h1><script>var x = 1 + 1;</script></body></html>",
        config);
    CHECK(page != NULL, "web2md_page_open_from_html returns a handle");
    if (page != NULL) {
        char *id = take(web2md_page_id(page));
        CHECK(id != NULL && strlen(id) > 0, "web2md_page_id returns an id");
        if (id != NULL) {
            web2md_string_free(id);
        }

        CHECK(web2md_page_render(page) == 0, "web2md_page_render succeeds");
        CHECK(web2md_page_state(page) == 3, "a rendered page is stable");

        markdown = take(web2md_page_markdown(page));
        CHECK(markdown != NULL && strstr(markdown, "Page body") != NULL,
              "web2md_page_markdown returns Markdown");
        if (markdown != NULL) {
            web2md_string_free(markdown);
        }

        char *value = take(web2md_page_eval(page, "x"));
        CHECK(value != NULL && strcmp(value, "2") == 0,
              "web2md_page_eval evaluates JavaScript");
        if (value != NULL) {
            web2md_string_free(value);
        }

        CHECK(web2md_page_execute(page, "var y = 41;") == 0, "web2md_page_execute");
        value = take(web2md_page_eval(page, "y + 1"));
        CHECK(value != NULL && strcmp(value, "42") == 0,
              "the executed statement is visible to later evaluations");
        if (value != NULL) {
            web2md_string_free(value);
        }

        web2md_page_free(page);
    }
    web2md_config_free(config);

    /* --- user-agent helpers ---------------------------------------------- */
    char *agent = take(web2md_resolve_user_agent("Firefox"));
    CHECK(agent != NULL && strstr(agent, "Firefox") != NULL,
          "web2md_resolve_user_agent resolves presets");
    if (agent != NULL) {
        web2md_string_free(agent);
    }

    char *presets = take(web2md_user_agent_presets());
    CHECK(presets != NULL && strstr(presets, "firefox") != NULL,
          "web2md_user_agent_presets lists the presets");
    if (presets != NULL) {
        web2md_string_free(presets);
    }

    if (failures != 0) {
        fprintf(stderr, "%d check(s) failed\n", failures);
        return 1;
    }
    printf("ALL C ABI CHECKS PASSED\n");
    return 0;
}
