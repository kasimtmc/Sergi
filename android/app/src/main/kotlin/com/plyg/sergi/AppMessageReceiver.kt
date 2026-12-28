package com.plyg.sergi

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

/** Another plyGround app's message through Konrul (`apps.send` with `open`; only Konrul, holding the permission, can
 *  send it): its body to Sergi's side, which shows what it asks for (Raf's photo or video of another device). */
class AppMessageReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val body = intent.getStringExtra("com.plyg.airlink.extra.BODY") ?: return
        SergiBridge.appMessage(body)
    }
}
