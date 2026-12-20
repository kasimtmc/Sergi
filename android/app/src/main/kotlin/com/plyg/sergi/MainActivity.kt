package com.plyg.sergi

import android.content.Intent
import android.content.IntentSender
import android.os.Bundle
import dev.kompozr.KompozActivity

/** Sergi's activity: drawn by KompozR (libsergi.so); SergiBridge is what the Rust side calls for Android's media. */
class MainActivity : KompozActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        SergiBridge.init(this)
        SergiBridge.handleIntent(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        SergiBridge.handleIntent(intent)
    }

    @Deprecated("Activity's own result path (KompozActivity is a plain Activity)")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        @Suppress("DEPRECATION") super.onActivityResult(requestCode, resultCode, data)
        SergiBridge.activityResult(requestCode, resultCode, data)
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        SergiBridge.permissionsResult()
    }

    // (every startActivity comes through these two)
    @Deprecated("Activity's own result path (KompozActivity is a plain Activity)")
    override fun startActivityForResult(intent: Intent, requestCode: Int, options: Bundle?) {
        SergiBridge.opensSystemScreen(true)
        @Suppress("DEPRECATION") super.startActivityForResult(intent, requestCode, options)
    }

    @Deprecated("Activity's own result path (KompozActivity is a plain Activity)")
    override fun startIntentSenderForResult(
        intent: IntentSender, requestCode: Int, fillInIntent: Intent?, flagsMask: Int, flagsValues: Int, extraFlags: Int, options: Bundle?,
    ) {
        SergiBridge.opensSystemScreen(true)
        @Suppress("DEPRECATION") super.startIntentSenderForResult(intent, requestCode, fillInIntent, flagsMask, flagsValues, extraFlags, options)
    }

    // A swipe to the recent apps pauses the activity about a second later, right before it is stopped: too late to draw
    // anything. This comes as the swipe starts. (In a split screen it only means the other app was touched.)
    override fun onTopResumedActivityChanged(isTopResumedActivity: Boolean) {
        super.onTopResumedActivityChanged(isTopResumedActivity)
        if (isTopResumedActivity || !isInMultiWindowMode) SergiBridge.frontChanged(isTopResumedActivity)
    }

    override fun onResume() {
        super.onResume()
        SergiBridge.opensSystemScreen(false)
        // A permission changed in the system's settings while away: the library is read again.
        SergiBridge.resumed()
    }
}
