package io.github.romikamreliya.soundsetu

import android.Manifest.permission.RECORD_AUDIO
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager.PERMISSION_GRANTED
import android.content.pm.ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK
import android.content.pm.ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.os.PowerManager.PROXIMITY_SCREEN_OFF_WAKE_LOCK
import android.os.PowerManager.RELEASE_FLAG_WAIT_FOR_NO_PROXIMITY
import android.os.SystemClock
import android.util.Log

/**
 * Keeps the Rust engine running while the app is in the background or the phone is locked, and
 * shows it in a notification. It asks the engine once a second and ends when there is nothing to
 * keep.
 */
class SoundService : Service() {
    private val clock = Handler(Looper.getMainLooper())
    private var wifi: WifiManager.WifiLock? = null
    private var awake: PowerManager.WakeLock? = null
    private var ear: PowerManager.WakeLock? = null
    private var shown = -1
    private var lostSince = 0L

    private val look = object : Runnable {
        override fun run() {
            val now = status()
            if (now % 8 != LOST) lostSince = 0
            else if (lostSince == 0L) lostSince = SystemClock.elapsedRealtime()
            val waitedLong =
                lostSince != 0L && SystemClock.elapsedRealtime() - lostSince > KEEP_SEARCHING_MS
            if (now % 8 == IDLE || waitedLong) return stopSelf()
            AudioPorts.useHeadsetMic(now % 8 == CONNECTED && now and 32 != 0)
            darkAtTheEar(now % 8 == CONNECTED && now and 64 != 0)
            AudioPorts.lookAtVolume()
            if (now != shown) {
                shown = now
                getSystemService(NotificationManager::class.java).notify(ID, notification(now))
            }
            clock.postDelayed(this, 1000)
        }
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        val channel = NotificationChannel(
            CHANNEL,
            "Connection",
            NotificationManager.IMPORTANCE_LOW,
        )
        getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
        val mode =
            if (Build.VERSION.SDK_INT >= 29) WifiManager.WIFI_MODE_FULL_LOW_LATENCY
            else @Suppress("DEPRECATION") WifiManager.WIFI_MODE_FULL_HIGH_PERF
        wifi = getSystemService(WifiManager::class.java)
            .createWifiLock(mode, "SoundSetu").apply { acquire() }
        awake = getSystemService(PowerManager::class.java)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "SoundSetu:sound")
            .apply { @Suppress("WakelockTimeout") acquire() }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            MUTE -> command(1)
            DISCONNECT -> command(2)
        }
        val now = status()
        try {
            if (Build.VERSION.SDK_INT >= 30) {
                // the microphone needs its own type, which is refused without the permission
                val mic = checkSelfPermission(RECORD_AUDIO) == PERMISSION_GRANTED
                val types = FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK or
                    if (mic) FOREGROUND_SERVICE_TYPE_MICROPHONE else 0
                startForeground(ID, notification(now), types)
            } else {
                startForeground(ID, notification(now))
            }
        } catch (e: RuntimeException) {
            // refused while the app is in the background; it works while the screen is open
            Log.w("SoundSetu", "cannot stay in the background", e)
        }
        clock.removeCallbacks(look)
        clock.post(look)
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        clock.removeCallbacks(look)
        AudioPorts.useHeadsetMic(false)
        darkAtTheEar(false)
        wifi?.release()
        awake?.release()
        super.onDestroy()
    }

    /** As in a phone call: the screen is off while the phone is at the ear, so no cheek taps it. */
    private fun darkAtTheEar(on: Boolean) {
        val lock = ear ?: getSystemService(PowerManager::class.java)
            .takeIf { it.isWakeLockLevelSupported(PROXIMITY_SCREEN_OFF_WAKE_LOCK) }
            ?.newWakeLock(PROXIMITY_SCREEN_OFF_WAKE_LOCK, "SoundSetu:ear")
            ?.also { ear = it } ?: return
        if (on && !lock.isHeld) @Suppress("WakelockTimeout") lock.acquire()
        else if (!on && lock.isHeld) lock.release(RELEASE_FLAG_WAIT_FOR_NO_PROXIMITY)
    }

    private fun notification(status: Int): Notification {
        fun later(action: String) = PendingIntent.getService(
            this,
            0,
            Intent(this, SoundService::class.java).setAction(action),
            PendingIntent.FLAG_IMMUTABLE,
        )
        val open = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE,
        )
        val muted = status and 8 != 0
        val mic = status and 16 != 0
        val connected = status % 8 == CONNECTED
        val text = when {
            status % 8 == LOST -> "Connection lost. Tap to see why."
            !connected -> "Connecting…"
            mic && muted -> "Connected. Microphone is muted."
            mic -> "Connected. Microphone is on."
            else -> "Connected"
        }
        return Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_stat_soundsetu)
            .setContentTitle("SoundSetu")
            .setContentText(text)
            .setContentIntent(open)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .apply {
                if (connected && mic) {
                    addAction(action(if (muted) "Unmute mic" else "Mute mic", later(MUTE)))
                }
                addAction(action("Disconnect", later(DISCONNECT)))
                if (Build.VERSION.SDK_INT >= 31) {
                    setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE)
                }
            }
            .build()
    }

    private fun action(title: String, intent: PendingIntent) =
        Notification.Action.Builder(null, title, intent).build()

    companion object {
        // `app/rust/src/native.rs`
        @JvmStatic private external fun status(): Int
        @JvmStatic private external fun command(what: Int)

        init {
            System.loadLibrary("rust_lib_soundsetu")
        }

        private const val IDLE = 0
        private const val CONNECTED = 2
        private const val LOST = 3
        private const val ID = 1
        private const val CHANNEL = "connection"
        private const val MUTE = "mute"
        private const val DISCONNECT = "disconnect"
        private const val KEEP_SEARCHING_MS = 10 * 60 * 1000

        fun start(context: Context) {
            try {
                context.startForegroundService(Intent(context, SoundService::class.java))
            } catch (e: RuntimeException) {
                Log.w("SoundSetu", "cannot start in the background", e)
            }
        }
    }
}
