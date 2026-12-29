package com.web2md

/**
 * Thrown when a native `web2md` call fails.
 *
 * The message is the one produced by the Rust engine, for example
 * `"HTTP request failed: error sending request ..."`.
 */
class Web2MdException(message: String) : RuntimeException(message)
