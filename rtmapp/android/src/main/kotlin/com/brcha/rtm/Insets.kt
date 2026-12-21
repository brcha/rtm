package com.brcha.rtm

import android.app.Activity
import android.view.WindowInsets

object Insets {
    /** Implemented by the library: stores the values and returns at once. */
    @JvmStatic
    external fun set(left: Int, top: Int, right: Int, bottom: Int)
}

/**
 * Reports the thickness of the system bars and the display cutout to the library, which keeps its
 * content out from under them and paints them. The window is drawn edge to edge and NativeActivity
 * draws on the window's own surface, so only the library can do this.
 */
fun Activity.reportInsets() {
    window.decorView.setOnApplyWindowInsetsListener { _, insets ->
        val bars = insets.getInsets(
            WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout()
        )
        Insets.set(bars.left, bars.top, bars.right, bars.bottom)
        insets
    }
    window.decorView.requestApplyInsets()
}
