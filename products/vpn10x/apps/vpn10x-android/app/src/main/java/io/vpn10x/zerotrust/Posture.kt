package io.vpn10x.zerotrust

import android.app.KeyguardManager
import android.app.admin.DevicePolicyManager
import android.content.Context
import android.content.RestrictionsManager
import android.os.Build
import android.os.UserManager
import io.vpn10x.zerotrust.core.PostureSignal

/**
 * What this device can honestly say about itself, under the names every client
 * uses. A question Android won't answer is `unknown`, never a guess.
 */
object Posture {
    const val CONTROL_PLANE_RESTRICTION = "control_plane_url"

    fun collect(context: Context): List<PostureSignal> {
        val policy = context.getSystemService(DevicePolicyManager::class.java)
        val encrypted = policy.storageEncryptionStatus in setOf(
            DevicePolicyManager.ENCRYPTION_STATUS_ACTIVE,
            DevicePolicyManager.ENCRYPTION_STATUS_ACTIVE_DEFAULT_KEY,
            DevicePolicyManager.ENCRYPTION_STATUS_ACTIVE_PER_USER,
        )
        // Encryption protects nothing at rest if the phone opens without a lock.
        val locked = context.getSystemService(KeyguardManager::class.java).isDeviceSecure
        val managed = !context.getSystemService(RestrictionsManager::class.java).applicationRestrictions.isEmpty ||
            (Build.VERSION.SDK_INT >= 30 && context.getSystemService(UserManager::class.java).isManagedProfile)
        return listOf(
            PostureSignal("os_version", "pass", "Android ${Build.VERSION.RELEASE}, patch ${Build.VERSION.SECURITY_PATCH}"),
            PostureSignal("agent_version", "pass", BuildConfig.VERSION_NAME),
            PostureSignal(
                "disk_encryption",
                if (encrypted && locked) "pass" else "fail",
                when {
                    !locked -> "No screen lock is set, so stored data is not protected"
                    !encrypted -> "Storage is not encrypted"
                    else -> "Storage is encrypted and a screen lock is set"
                },
            ),
            PostureSignal(
                "device_management",
                if (managed) "pass" else "unknown",
                if (managed) "Managed by your organisation" else "Android doesn't say whether this device is managed",
            ),
            PostureSignal("firewall", "unsupported", "Android has no firewall to check"),
        )
    }

    /** The address an MDM server set for this app. */
    fun managedControlPlane(context: Context): String? =
        context.getSystemService(RestrictionsManager::class.java).applicationRestrictions
            .getString(CONTROL_PLANE_RESTRICTION)?.takeIf(String::isNotBlank)
}
