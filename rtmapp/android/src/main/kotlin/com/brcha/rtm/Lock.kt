package com.brcha.rtm

import android.app.Activity
import android.app.KeyguardManager
import android.content.Context
import android.hardware.biometrics.BiometricManager.Authenticators
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.CancellationSignal
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import android.security.keystore.UserNotAuthenticatedException
import android.util.Log
import java.security.Key
import java.security.KeyFactory
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.UnrecoverableKeyException
import java.security.spec.MGF1ParameterSpec
import java.security.spec.X509EncodedKeySpec
import java.util.concurrent.Executors
import javax.crypto.Cipher
import javax.crypto.spec.OAEPParameterSpec
import javax.crypto.spec.PSource

/**
 * The phone's side of the lock over the app's saved key and tokens: an RSA key pair in the Android
 * Keystore wraps the store's data key, and only its private half needs the user. Each call of [wrap]
 * and [unwrap] ends in one call of [done].
 */
object Lock {
    /** Implemented by the library: stores a code of its `access` module and that code's bytes. */
    @JvmStatic
    external fun done(code: Int, bytes: ByteArray?)

    private const val WRAPPED = 0
    private const val KEY = 1
    private const val CLOSED = 2
    private const val DISMISSED = 3
    private const val DESTROYED = 4
    private const val FAILED = 5

    private const val TAG = "rtm"
    private const val STORE = "AndroidKeyStore"
    private const val ALIAS = "rtm.lock"
    private const val INVALIDATED = "User changed or deleted their auth credentials"

    /** How long one authentication, the phone's own unlock included, keeps the key usable. */
    private const val WINDOW_SECONDS = 300
    private const val ALLOWED =
        Authenticators.BIOMETRIC_STRONG or Authenticators.DEVICE_CREDENTIAL

    // The Keystore's OAEP uses SHA-1 for the mask function whatever the main digest is.
    private val OAEP = OAEPParameterSpec(
        "SHA-256", "MGF1", MGF1ParameterSpec.SHA1, PSource.PSpecified.DEFAULT
    )

    private val executor = Executors.newSingleThreadExecutor()

    fun secure(context: Context): Boolean = keyguard(context).isDeviceSecure

    fun wrap(key: ByteArray) = background {
        store().deleteEntry(ALIAS)
        generate()
        // Rebuilt from its encoding, the public half needs no authentication.
        val encoded = store().getCertificate(ALIAS).publicKey.encoded
        val publicKey = KeyFactory.getInstance(KeyProperties.KEY_ALGORITHM_RSA)
            .generatePublic(X509EncodedKeySpec(encoded))
        done(WRAPPED, cipher(Cipher.ENCRYPT_MODE, publicKey).doFinal(key))
    }

    fun unwrap(activity: Activity, wrapped: ByteArray, ask: Boolean) = background {
        decrypt(activity, wrapped, ask)
    }

    private fun background(work: () -> Unit) = executor.execute {
        try {
            work()
        } catch (e: Exception) {
            failed(e)
        }
    }

    private fun failed(e: Exception) {
        Log.w(TAG, "lock", e)
        done(FAILED, "the phone's key failed: ${e.javaClass.name}: ${e.message}".toByteArray())
    }

    private fun keyguard(context: Context) = context.getSystemService(KeyguardManager::class.java)

    private fun store() = KeyStore.getInstance(STORE).apply { load(null) }

    private fun cipher(mode: Int, key: Key) =
        Cipher.getInstance("RSA/ECB/OAEPPadding").apply { init(mode, key, OAEP) }

    /** The key's parameters are fixed here: an installation keeps the key it has made. */
    private fun generate() {
        val spec = KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_DECRYPT)
            .setKeySize(4096)
            .setDigests(KeyProperties.DIGEST_SHA256)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_RSA_OAEP)
            .setUserAuthenticationRequired(true)
            .setUserAuthenticationParameters(
                WINDOW_SECONDS,
                KeyProperties.AUTH_BIOMETRIC_STRONG or KeyProperties.AUTH_DEVICE_CREDENTIAL,
            )
        // Android documents faults in this before version 15.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.VANILLA_ICE_CREAM) {
            spec.setUnlockedDeviceRequired(true)
        }
        KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_RSA, STORE).apply {
            initialize(spec.build())
            generateKeyPair()
        }
    }

    private fun decrypt(activity: Activity, wrapped: ByteArray, ask: Boolean) {
        try {
            val key = store().getKey(ALIAS, null)
            if (key == null) {
                done(DESTROYED, null)
            } else {
                done(KEY, cipher(Cipher.DECRYPT_MODE, key).doFinal(wrapped))
            }
        } catch (e: KeyPermanentlyInvalidatedException) {
            done(DESTROYED, null)
        } catch (e: Exception) {
            // `getKey` reports an invalidated key like this, with the cause dropped. Match nothing
            // wider: `DESTROYED` discards the saved key and tokens.
            if (e is UnrecoverableKeyException && e.message == INVALIDATED) {
                done(DESTROYED, null)
                return
            }
            val locked = keyguard(activity).isDeviceLocked
            if (!locked && e !is UserNotAuthenticatedException) throw e
            if (!locked && ask) prompt(activity, wrapped) else done(CLOSED, null)
        }
    }

    private fun prompt(activity: Activity, wrapped: ByteArray) {
        // A failed attempt is not reported: it leaves the prompt open.
        val callback = object : BiometricPrompt.AuthenticationCallback() {
            override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                unwrap(activity, wrapped, false)
            }

            override fun onAuthenticationError(errorCode: Int, errString: CharSequence?) {
                Log.i(TAG, "lock: the prompt ended, $errorCode $errString")
                done(DISMISSED, null)
            }
        }
        activity.runOnUiThread {
            try {
                BiometricPrompt.Builder(activity)
                    .setTitle("Unlock rtm")
                    .setSubtitle("For the app's saved SSH key and tokens")
                    .setAllowedAuthenticators(ALLOWED)
                    .build()
                    .authenticate(CancellationSignal(), activity.mainExecutor, callback)
            } catch (e: Exception) {
                failed(e)
            }
        }
    }
}
