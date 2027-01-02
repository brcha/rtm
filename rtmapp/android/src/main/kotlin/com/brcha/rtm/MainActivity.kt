package com.brcha.rtm

import android.app.NativeActivity
import android.content.ClipData
import android.content.ClipboardManager
import android.content.res.Configuration
import android.os.Bundle
import android.os.Process
import android.view.ViewGroup
import android.view.WindowInsetsController
import android.view.WindowManager.LayoutParams

class MainActivity : NativeActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Android 11 to 14 do not force an edge-to-edge window; from Android 15 on it is forced and
        // this call is deprecated.
        @Suppress("DEPRECATION")
        window.setDecorFitsSystemWindows(false)
        reportInsets()
        val keyboard = KeyboardTarget(this)
        addContentView(keyboard, ViewGroup.LayoutParams(1, 1))
        keyboard.requestFocus()
        // The focused view edits text, so the keyboard would open at start. Set here because
        // NativeActivity overrides the manifest's `windowSoftInputMode`.
        @Suppress("DEPRECATION")
        window.setSoftInputMode(
            LayoutParams.SOFT_INPUT_STATE_HIDDEN or LayoutParams.SOFT_INPUT_ADJUST_RESIZE
        )
    }

    // `uiMode` is in the manifest's `configChanges`, so a change of the night mode arrives here.
    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        val night = newConfig.uiMode and Configuration.UI_MODE_NIGHT_MASK
        SystemTheme.set(night == Configuration.UI_MODE_NIGHT_YES)
    }

    // Before `super`: the app writes its changes and queues its syncs in a frame, and may draw none
    // once the library learns of the pause.
    override fun onPause() {
        Leave.pause()
        super.onPause()
    }

    override fun onResume() {
        super.onResume()
        Leave.resume()
    }

    // winit never ends its event loop and cannot build a second one, so a process that outlives the
    // activity fails the next start. Ending the process here, once the running Git work has ended or
    // its limit has passed, makes every start a new one; it dies before this returns, so
    // `super.onDestroy()` is not called.
    override fun onDestroy() {
        Leave.finish()
        Process.killProcess(Process.myPid())
    }

    /** Whether the phone has a screen lock. Called by the library, as are the next two. */
    fun lockSecure(): Boolean = Lock.secure(this)

    /** Wraps the data key under a new key of the phone's; the answer goes to [Lock.done]. */
    fun lockWrap(key: ByteArray) = Lock.wrap(key)

    /** Unwraps the data key, with the phone's prompt if `ask` is set; answers as [lockWrap]. */
    fun lockUnwrap(wrapped: ByteArray, ask: Boolean) = Lock.unwrap(this, wrapped, ask)

    /** The clipboard's first item as text, empty when there is none. Called by the library. */
    fun clipboardText(): String {
        val clip = getSystemService(ClipboardManager::class.java).primaryClip
        if (clip == null || clip.itemCount == 0) return ""
        return clip.getItemAt(0).coerceToText(this).toString()
    }

    /** Called by the library with what the app has copied. */
    fun setClipboardText(text: String) {
        getSystemService(ClipboardManager::class.java)
            .setPrimaryClip(ClipData.newPlainText(null, text))
    }

    /** Called by the library with the theme the app shows, for the navigation bar's buttons. */
    fun setBars(dark: Boolean) {
        runOnUiThread {
            val light = WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
            window.insetsController?.setSystemBarsAppearance(if (dark) 0 else light, light)
        }
    }

    companion object {
        init {
            // Before the activity starts, so the native functions resolve by name.
            System.loadLibrary("rtmapp")
        }
    }
}
