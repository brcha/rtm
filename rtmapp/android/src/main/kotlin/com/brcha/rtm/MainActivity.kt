package com.brcha.rtm

import android.app.NativeActivity
import android.os.Bundle
import android.os.Process

class MainActivity : NativeActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Android 11 to 14 do not force an edge-to-edge window; from Android 15 on it is forced and
        // this call is deprecated.
        @Suppress("DEPRECATION")
        window.setDecorFitsSystemWindows(false)
        reportInsets()
    }

    // winit never ends its event loop and cannot build a second one, so a process that outlives the
    // activity fails the next start. Ending the process here makes every start a new one; it dies
    // before this returns, so `super.onDestroy()` is not called.
    // shortcut: a running sync is cut; finish it here before exiting once the Android build syncs.
    override fun onDestroy() {
        Process.killProcess(Process.myPid())
    }

    companion object {
        init {
            // Before the activity starts, so the native function of `Insets` resolves by name.
            System.loadLibrary("rtmapp")
        }
    }
}
