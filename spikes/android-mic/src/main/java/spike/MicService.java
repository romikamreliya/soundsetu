package spike;

import android.app.*;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.media.*;
import android.os.*;
import android.util.Log;
import java.io.*;
import java.net.*;
import java.nio.*;

/**
 * Waits on localhost:4010 (reached with `adb forward`). When a client connects, only then
 * opens the mic and streams 10 ms blocks: int64 mic delay in microseconds, 480 x int16.
 */
public class MicService extends Service {
    static final int RATE = 48000, FRAMES = 480;
    private ServerSocket server;
    private boolean micType;

    private void foreground(boolean mic) {
        NotificationManager nm = getSystemService(NotificationManager.class);
        nm.createNotificationChannel(new NotificationChannel("s", "Spike", NotificationManager.IMPORTANCE_LOW));
        Notification n = new Notification.Builder(this, "s").setContentTitle("Mic spike ready")
                .setSmallIcon(android.R.drawable.ic_btn_speak_now).build();
        int type = ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK;
        if (mic) type |= ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE;
        startForeground(1, n, type);
        micType = mic;
    }

    @Override
    public int onStartCommand(Intent i, int flags, int id) {
        foreground(i == null || i.getBooleanExtra("mic", true));
        if (server == null) {
            getSystemService(PowerManager.class)
                    .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "soundsetu:spike").acquire(10 * 60 * 1000L);
            try {
                server = new ServerSocket(4010, 1, InetAddress.getByName("127.0.0.1"));
            } catch (IOException e) {
                throw new RuntimeException(e);
            }
            new Thread(this::serve).start();
        }
        return START_NOT_STICKY;
    }

    private void serve() {
        android.os.Process.setThreadPriority(android.os.Process.THREAD_PRIORITY_URGENT_AUDIO);
        while (true) {
            try (Socket s = server.accept()) {
                s.setTcpNoDelay(true);
                if (!micType) {
                    try {
                        foreground(true);
                        Log.i("spike", "mic type added late: allowed");
                    } catch (Exception e) {
                        Log.i("spike", "mic type added late: " + e);
                    }
                }
                stream(s.getOutputStream());
            } catch (Exception e) {
                Log.i("spike", "client ended: " + e);
            }
        }
    }

    private void stream(OutputStream out) throws IOException {
        int min = AudioRecord.getMinBufferSize(RATE, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT);
        AudioRecord rec = new AudioRecord.Builder()
                .setAudioSource(MediaRecorder.AudioSource.VOICE_RECOGNITION)
                .setAudioFormat(new AudioFormat.Builder().setSampleRate(RATE)
                        .setChannelMask(AudioFormat.CHANNEL_IN_MONO)
                        .setEncoding(AudioFormat.ENCODING_PCM_16BIT).build())
                .setBufferSizeInBytes(min).build();
        Log.i("spike", "min buffer frames " + min / 2 + " state " + rec.getState());
        try {
            rec.startRecording();
            short[] pcm = new short[FRAMES];
            ByteBuffer b = ByteBuffer.allocate(8 + FRAMES * 2).order(ByteOrder.LITTLE_ENDIAN);
            AudioTimestamp ts = new AudioTimestamp();
            long read = 0;
            while (true) {
                int n = rec.read(pcm, 0, FRAMES);
                if (n != FRAMES) throw new IOException("read " + n);
                long delay = -1;
                // age of the newest sample in this block
                if (rec.getTimestamp(ts, AudioTimestamp.TIMEBASE_MONOTONIC) == AudioRecord.SUCCESS) {
                    long at = ts.nanoTime + (read + FRAMES - ts.framePosition) * 1_000_000_000L / RATE;
                    delay = (System.nanoTime() - at) / 1000;
                }
                read += n;
                b.clear();
                b.putLong(delay);
                b.asShortBuffer().put(pcm);
                out.write(b.array());
            }
        } finally {
            rec.release();
        }
    }

    @Override
    public IBinder onBind(Intent i) {
        return null;
    }
}
