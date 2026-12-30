package com.web2md.sample

import android.app.Activity
import android.os.Bundle
import android.view.ViewGroup
import android.widget.Button
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import com.web2md.Config
import com.web2md.Web2Md

/**
 * Minimal sample: one button that converts a page to Markdown with web2md.
 *
 * Fetching and rendering happen on a background thread; the native calls are
 * blocking by design.
 */
class MainActivity : Activity() {

    private val output = TextView(this)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        val button = Button(this).apply {
            text = "Convert https://example.com"
            setOnClickListener { convertExample() }
        }

        // Route web2md's HTTP requests through Android's native resolver.
        // This is process-wide and can be changed with Web2Md.useDefaultDns().
        Web2Md.useAndroidDns()

        output.text =
            "web2md ${Web2Md.version}\n\nPress the button to convert a page."

        val scroll = ScrollView(this).apply {
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                0,
                1f,
            )
            addView(output)
        }

        setContentView(
            LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                addView(button)
                addView(scroll)
            },
        )
    }

    private fun convertExample() {
        output.text = "Converting…"

        Thread {
            try {
                Config().use { config ->
                    config.enableJs(false)
                    val markdown = Web2Md.convertUrl("https://example.com", config)
                    runOnUiThread { output.text = markdown }
                }
            } catch (error: Exception) {
                runOnUiThread { output.text = "Error: ${error.message}" }
            }
        }.start()
    }
}
