package io.vpn10x.zerotrust

import android.content.Intent
import android.net.VpnService
import android.os.Build
import android.os.Bundle
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.By
import androidx.test.uiautomator.BySelector
import androidx.test.uiautomator.UiDevice
import androidx.test.uiautomator.UiObject2
import androidx.test.uiautomator.Until
import java.io.File
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeNotNull
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The app on a device, against a control plane and gateway that are really
 * running: signs in, connects, reaches something private, disconnects.
 * Skipped unless told where they are; see docs/ANDROID.md.
 *
 *     -e controlPlane http://127.0.0.1:8080 -e privateHost wiki.internal.example.com
 */
@RunWith(AndroidJUnit4::class)
class LiveTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val arguments: Bundle = InstrumentationRegistry.getArguments()
    private val device = UiDevice.getInstance(instrumentation)

    @Test
    fun signInConnectReachSomethingPrivateAndDisconnect() {
        val controlPlane = arguments.getString("controlPlane")
        assumeNotNull(controlPlane)
        val context = instrumentation.targetContext
        if (Build.VERSION.SDK_INT >= 33) {
            device.executeShellCommand("pm grant ${context.packageName} android.permission.POST_NOTIFICATIONS")
        }
        val launch = context.packageManager.getLaunchIntentForPackage(context.packageName)!!
        context.startActivity(launch.addFlags(Intent.FLAG_ACTIVITY_CLEAR_TASK or Intent.FLAG_ACTIVITY_NEW_TASK))

        if (device.wait(Until.hasObject(By.text("Development sign-in")), 3_000) != true) {
            find(By.clazz("android.widget.EditText")).text = controlPlane
            shot("1-address")
            find(By.text("Continue")).click()
        }
        find(By.text("Development sign-in"))
        shot("2-sign-in")
        device.findObjects(By.clazz("android.widget.EditText")).last().text =
            arguments.getString("email") ?: "alice@example.com"
        find(By.text("Development sign-in")).click()

        find(By.desc("Connect"))
        shot("3-signed-in")
        val privateHost = arguments.getString("privateHost")
        if (privateHost != null) assertFalse("reachable without the VPN", reaches(privateHost))

        find(By.desc("Connect")).click()
        // Android's own question, the first time only.
        if (VpnService.prepare(context) != null) find(By.res("android:id/button1")).click()
        find(By.text("Connected"), 30_000)
        shot("4-connected")
        if (privateHost != null) assertTrue("not reachable through the VPN", reaches(privateHost))

        if (arguments.getString("stayConnected") != null) return
        find(By.desc("Disconnect")).click()
        find(By.desc("Connect"))
        if (privateHost != null) assertFalse("reachable after disconnecting", reaches(privateHost))
    }

    /**
     * By name, so private DNS has to work too. From the shell's own user,
     * because this app is deliberately outside the tunnel.
     */
    private fun reaches(host: String) =
        " 0% packet loss" in device.executeShellCommand("ping -c 1 -W 3 $host")

    private fun find(what: BySelector, within: Long = 15_000): UiObject2 =
        device.wait(Until.findObject(what), within) ?: run {
            shot("missing")
            throw AssertionError("not on screen: $what")
        }

    private fun shot(name: String) {
        device.waitForIdle()
        device.takeScreenshot(File(instrumentation.targetContext.getExternalFilesDir(null), "$name.png"))
    }
}
