package com.web2md

import java.util.concurrent.ExecutionException
import java.util.concurrent.Executors

/**
 * Runs every native call on a single dedicated thread with a large stack.
 *
 * Two reasons:
 *
 * 1. **Stack size.** Android gives Java threads a small stack (around 1 MB),
 *    which is not enough for the JavaScript engine and the HTML parser. Native
 *    calls run on a thread with a 16 MB stack instead; a stack overflow there
 *    would otherwise kill the process with a native crash.
 * 2. **Thread affinity.** A [Page] handle is bound to the thread that created
 *    it, because the native engine keeps a `!Send` JavaScript context inside
 *    it. Routing every call through this one thread guarantees that.
 *
 * Calls are also serialised, so two threads can never use the same handle at
 * the same time.
 */
internal object NativeExecutor {

    private const val STACK_SIZE_BYTES = 16L * 1024 * 1024

    @Volatile
    private var workerThread: Thread? = null

    private val executor = Executors.newSingleThreadExecutor { runnable ->
        Thread(null, runnable, "web2md-native", STACK_SIZE_BYTES).also {
            it.isDaemon = true
            workerThread = it
        }
    }

    /**
     * Runs [block] on the native worker thread and waits for the result.
     *
     * If this is already the worker thread the block runs inline, so nested
     * calls cannot deadlock.
     */
    fun <T> call(block: () -> T): T {
        if (Thread.currentThread() === workerThread) return block()
        return try {
            executor.submit(java.util.concurrent.Callable { block() }).get()
        } catch (error: ExecutionException) {
            throw error.cause ?: error
        } catch (error: InterruptedException) {
            Thread.currentThread().interrupt()
            throw error
        }
    }
}
