package com.brcha.rtm

import android.content.Context
import android.text.InputType
import android.view.KeyEvent
import android.view.View
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection

/**
 * Tells the keyboard that it edits text. NativeActivity has no view that does, and the keyboard
 * then shows the rows it keeps for unknown input, a number row among them. Typing still reaches
 * the library as key events.
 */
class KeyboardTarget(context: Context) : View(context) {
    init {
        isFocusable = true
        isFocusableInTouchMode = true
    }

    override fun onCheckIsTextEditor() = true

    override fun onCreateInputConnection(attrs: EditorInfo): InputConnection {
        attrs.inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
        attrs.imeOptions =
            EditorInfo.IME_FLAG_NO_FULLSCREEN or EditorInfo.IME_FLAG_NO_EXTRACT_UI
        return object : BaseInputConnection(this, false) {
            // What the keyboard is still composing is already in the field, to be replaced.
            private var composing = ""

            override fun setComposingText(text: CharSequence, newCursorPosition: Int): Boolean {
                replaceComposing(text)
                composing = text.toString()
                return true
            }

            override fun commitText(text: CharSequence, newCursorPosition: Int): Boolean {
                replaceComposing(text)
                composing = ""
                return true
            }

            override fun finishComposingText(): Boolean {
                composing = ""
                return true
            }

            // The connection holds no text to delete from, so the field gets the keys.
            override fun deleteSurroundingText(beforeLength: Int, afterLength: Int): Boolean {
                repeat(beforeLength) { press(KeyEvent.KEYCODE_DEL) }
                repeat(afterLength) { press(KeyEvent.KEYCODE_FORWARD_DEL) }
                return true
            }

            // A swiped word arrives in one piece, and only a single character becomes key events.
            private fun replaceComposing(text: CharSequence) {
                // Only the ASCII characters reached the field.
                repeat(composing.count { it.code < 128 }) { press(KeyEvent.KEYCODE_DEL) }
                text.forEach { super.commitText(it.toString(), 1) }
            }

            private fun press(code: Int) {
                sendKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, code))
                sendKeyEvent(KeyEvent(KeyEvent.ACTION_UP, code))
            }
        }
    }

    // winit asks for the keyboard on the window's root view, which is ignored unless the focused
    // view stands in for it.
    override fun checkInputConnectionProxy(view: View) = view === rootView
}
