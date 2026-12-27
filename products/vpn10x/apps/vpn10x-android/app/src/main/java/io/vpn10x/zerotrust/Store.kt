package io.vpn10x.zerotrust

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import androidx.core.content.edit
import com.wireguard.crypto.Key
import com.wireguard.crypto.KeyPair
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * What is remembered between launches. Values are encrypted with a key held by
 * the Android Keystore, so a copy of this app's files is no use elsewhere.
 */
class Store(context: Context) {
    private val prefs = context.getSharedPreferences("vpn10x", Context.MODE_PRIVATE)

    var controlPlane by Text("control_plane")
    var token by Text("token")
    var email by Text("email")
    var networkId by Text("network")
    var sessionId by Text("session")

    /** Held only while the browser is open for a sign-in. */
    var verifier by Text("verifier")

    /** The person wants the VPN on; survives the process being killed. */
    var wanted: Boolean
        get() = prefs.getBoolean("wanted", false)
        set(value) = prefs.edit { putBoolean("wanted", value) }

    /**
     * One WireGuard key per person per control plane. A key belongs to whoever
     * registered it, so two people sharing a tablet must not share one.
     */
    fun keyPair(): KeyPair {
        val name = "wireguard|$controlPlane|$email"
        read(name)?.let { return KeyPair(Key.fromBase64(it)) }
        return KeyPair().also { write(name, it.privateKey.toBase64()) }
    }

    private inner class Text(private val name: String) {
        operator fun getValue(self: Any?, property: Any?): String? = read(name)
        operator fun setValue(self: Any?, property: Any?, value: String?) = write(name, value)
    }

    private fun read(name: String): String? {
        val stored = prefs.getString(name, null) ?: return null
        // Unreadable means the keystore key is gone (a reset, a restored
        // backup): the same as never having been stored.
        return runCatching {
            val bytes = Base64.decode(stored, Base64.NO_WRAP)
            val cipher = Cipher.getInstance(CIPHER)
            cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, bytes, 0, IV))
            cipher.updateAAD(name.toByteArray())
            cipher.doFinal(bytes, IV, bytes.size - IV).decodeToString()
        }.getOrNull()
    }

    private fun write(name: String, value: String?) {
        if (value == null) return prefs.edit { remove(name) }
        val cipher = Cipher.getInstance(CIPHER)
        cipher.init(Cipher.ENCRYPT_MODE, key())
        cipher.updateAAD(name.toByteArray())
        val sealed = cipher.iv + cipher.doFinal(value.toByteArray())
        prefs.edit { putString(name, Base64.encodeToString(sealed, Base64.NO_WRAP)) }
    }

    @Synchronized
    private fun key(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey(ALIAS, null) as SecretKey?)?.let { return it }
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").run {
            // Usable while the screen is locked: an always-on VPN reconnects then.
            init(
                KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .setKeySize(256)
                    .build(),
            )
            generateKey()
        }
    }

    private companion object {
        const val ALIAS = "vpn10x-store"
        const val CIPHER = "AES/GCM/NoPadding"
        const val IV = 12
    }
}
