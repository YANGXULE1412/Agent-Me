package com.yangxule1707.accountmanager

import android.app.Activity
import android.content.Intent
import android.os.Bundle

class ShareReceiverActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        handleShareIntent(intent)
    }

    override fun onNewIntent(intent: Intent?) {
        super.onNewIntent(intent)
        handleShareIntent(intent)
    }

    private fun handleShareIntent(intent: Intent?) {
        runCatching {
            if (intent?.action == Intent.ACTION_SEND && intent.type?.startsWith("text/") == true) {
                val rawText = intent.getStringExtra(Intent.EXTRA_TEXT)?.trim().orEmpty()
                val rawTitle = intent.getStringExtra(Intent.EXTRA_SUBJECT)?.trim().orEmpty()
                val extractedUrl = URL_REGEX.find(rawText)?.value?.trim().orEmpty()
                if (rawText.isNotEmpty() || extractedUrl.isNotEmpty() || rawTitle.isNotEmpty()) {
                    AccountSessionPlugin.enqueueSharedPayload(
                        text = rawText,
                        url = extractedUrl,
                        title = rawTitle,
                    )
                }
            }
            packageManager.getLaunchIntentForPackage(packageName)?.apply {
                addFlags(
                    Intent.FLAG_ACTIVITY_CLEAR_TOP or
                        Intent.FLAG_ACTIVITY_SINGLE_TOP or
                        Intent.FLAG_ACTIVITY_NEW_TASK,
                )
                startActivity(this)
            }
        }
        finish()
    }

    companion object {
        private val URL_REGEX = Regex("""https?://[^\s<>"]+""", RegexOption.IGNORE_CASE)
    }
}
