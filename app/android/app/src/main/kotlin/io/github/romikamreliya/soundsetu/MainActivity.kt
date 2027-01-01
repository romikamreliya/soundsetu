package io.github.romikamreliya.soundsetu

import android.Manifest.permission.POST_NOTIFICATIONS
import android.Manifest.permission.RECORD_AUDIO
import android.annotation.SuppressLint
import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.pm.PackageManager.PERMISSION_GRANTED
import android.net.Uri
import android.os.Build
import android.os.PowerManager
import android.provider.Settings
import androidx.core.content.FileProvider
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel
import java.io.File

/** The other side of `lib/platform.dart`. */
class MainActivity : FlutterActivity() {
    private var waiting: MethodChannel.Result? = null
    private var orOpenSettings = false

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        AudioPorts.watch(this)
        MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "soundsetu")
            .setMethodCallHandler { call, result ->
                when (call.method) {
                    "about" -> result.success(
                        mapOf("dir" to filesDir.path, "name" to deviceName()),
                    )
                    "askPermissions" -> {
                        orOpenSettings = call.arguments == true
                        askPermissions(result)
                    }
                    "keepRunning" -> {
                        SoundService.start(this)
                        result.success(null)
                    }
                    "runsFreely" -> result.success(
                        getSystemService(PowerManager::class.java)
                            .isIgnoringBatteryOptimizations(packageName),
                    )
                    "askToRunFreely" -> {
                        askToRunFreely()
                        result.success(null)
                    }
                    "install" -> {
                        install(File(call.arguments as String))
                        result.success(null)
                    }
                    else -> result.notImplemented()
                }
            }
    }

    /** The name the user gave the phone, as in Bluetooth and hotspot lists. */
    private fun deviceName(): String =
        Settings.Global.getString(contentResolver, Settings.Global.DEVICE_NAME) ?: Build.MODEL

    /** Some phones stop apps in the background to save battery, also while sound is playing. */
    @SuppressLint("BatteryLife")
    private fun askToRunFreely() {
        val app = Uri.fromParts("package", packageName, null)
        try {
            startActivity(Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, app))
        } catch (e: ActivityNotFoundException) {
            startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, app))
        }
    }

    /** Android asks the user, and refuses a file that is not signed with the key of this app. */
    private fun install(apk: File) {
        val address = FileProvider.getUriForFile(this, "$packageName.update", apk)
        startActivity(
            Intent(Intent.ACTION_VIEW)
                .setDataAndType(address, "application/vnd.android.package-archive")
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION),
        )
    }

    private fun askPermissions(result: MethodChannel.Result) {
        val wanted = buildList {
            add(RECORD_AUDIO)
            if (Build.VERSION.SDK_INT >= 33) add(POST_NOTIFICATIONS)
        }.filter { checkSelfPermission(it) != PERMISSION_GRANTED }
        if (wanted.isEmpty()) return result.success(true)
        waiting?.success(false)
        waiting = result
        requestPermissions(wanted.toTypedArray(), ASK)
    }

    override fun onRequestPermissionsResult(
        requestCode: Int,
        permissions: Array<out String>,
        grantResults: IntArray,
    ) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode != ASK) return
        val granted = checkSelfPermission(RECORD_AUDIO) == PERMISSION_GRANTED
        // Android does not ask again after two refusals
        if (!granted && orOpenSettings && !shouldShowRequestPermissionRationale(RECORD_AUDIO)) {
            val details = Uri.fromParts("package", packageName, null)
            startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, details))
        }
        waiting?.success(granted)
        waiting = null
    }

    private companion object {
        const val ASK = 1
    }
}
