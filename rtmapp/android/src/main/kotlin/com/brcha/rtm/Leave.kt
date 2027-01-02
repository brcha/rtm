package com.brcha.rtm

object Leave {
    /** Implemented by the library: waits, briefly, for the app to write and queue its syncs. */
    @JvmStatic
    external fun pause()

    /** Implemented by the library: the activity is in front again. */
    @JvmStatic
    external fun resume()

    /** Implemented by the library: waits, within a limit, for running Git work to end. */
    @JvmStatic
    external fun finish()
}
