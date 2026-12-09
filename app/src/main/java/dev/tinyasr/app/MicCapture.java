package dev.tinyasr.app;

import android.annotation.SuppressLint;
import android.content.Context;
import android.os.Build;
import android.media.AudioFormat;
import android.media.AudioRecord;
import android.media.MediaRecorder;
import android.os.Process;

/**
 * A live capture: the microphone is read on a plain thread and every 100 ms
 * chunk is handed to {@link Sink#onChunk} together with its level. The engine
 * call itself happens on the engine thread, so this class never blocks on it
 * for long: the sink may drop chunks if the recognizer falls behind.
 */
public final class MicCapture {

    private static final int RATE = 16000;

    public interface Sink {
        /** pcm is {@code length} bytes of 16 kHz mono PCM16LE; level is 0..1. */
        void onChunk(byte[] pcm, int length, float level);
    }

    private AudioRecord record;
    private Thread thread;
    private volatile boolean running;
    private volatile String failure;
    private int source;

    /** Try the normal recognition source, then MIC if the ROM rejects it. */
    @SuppressLint("MissingPermission")
    public void start(Context context, final Sink sink) {
        if (running) return;
        failure = null;
        int min = AudioRecord.getMinBufferSize(RATE, AudioFormat.CHANNEL_IN_MONO,
                AudioFormat.ENCODING_PCM_16BIT);
        int size = Math.max(min, RATE * 2 * 2);
        RuntimeException last = null;
        for (int candidate : new int[]{MediaRecorder.AudioSource.VOICE_RECOGNITION,
                MediaRecorder.AudioSource.MIC}) {
            AudioRecord attempt = null;
            try {
                if (Build.VERSION.SDK_INT >= 31) {
                    attempt = new AudioRecord.Builder().setContext(context)
                            .setAudioSource(candidate)
                            .setAudioFormat(new AudioFormat.Builder()
                                    .setSampleRate(RATE)
                                    .setChannelMask(AudioFormat.CHANNEL_IN_MONO)
                                    .setEncoding(AudioFormat.ENCODING_PCM_16BIT).build())
                            .setBufferSizeInBytes(size).build();
                } else {
                    attempt = new AudioRecord(candidate, RATE, AudioFormat.CHANNEL_IN_MONO,
                            AudioFormat.ENCODING_PCM_16BIT, size);
                }
                if (attempt.getState() != AudioRecord.STATE_INITIALIZED)
                    throw new IllegalStateException("microphone unavailable");
                attempt.startRecording();
                if (attempt.getRecordingState() != AudioRecord.RECORDSTATE_RECORDING)
                    throw new IllegalStateException("microphone did not start");
                record = attempt;
                source = candidate;
                break;
            } catch (RuntimeException e) {
                last = e;
                if (attempt != null) attempt.release();
                if (e instanceof SecurityException) throw e;
            }
        }
        if (record == null) throw new IllegalStateException("microphone unavailable", last);
        final AudioRecord capture = record;
        running = true;
        thread = new Thread(() -> {
            try {
                Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_AUDIO);
                byte[] buf = new byte[Engine.CHUNK_SAMPLES * 2];
                while (running) {
                    int n = capture.read(buf, 0, buf.length);
                    if (n < 0 && running) throw new IllegalStateException("AudioRecord.read: " + n);
                    if (n > 0 && running) sink.onChunk(buf, n, level(buf, n));
                    if (n == 0 && running) Thread.sleep(10);
                }
            } catch (Exception e) {
                if (running) failure = e.toString();
            } finally {
                running = false;
            }
        }, "tinyasr-mic");
        thread.start();
    }

    public String failure() { return failure; }
    public int source() { return source; }
    public boolean isRunning() { return running; }

    public void stop() {
        running = false;
        AudioRecord capture = record;
        if (capture != null) {
            try {
                capture.stop(); // unblock read before joining the capture thread
            } catch (IllegalStateException ignored) {
                // already stopped
            }
        }
        if (thread != null) {
            try {
                thread.join(2000);
            } catch (InterruptedException ignored) {
                Thread.currentThread().interrupt();
            }
            thread = null;
        }
        if (capture != null) {
            capture.release();
            record = null;
        }
    }

    private static float level(byte[] pcm16, int length) {
        double sum = 0;
        int samples = length / 2;
        for (int i = 0; i < samples; i++) {
            int lo = pcm16[2 * i] & 0xff;
            int hi = pcm16[2 * i + 1];
            int v = (hi << 8) | lo;
            double x = v / 32768.0;
            sum += x * x;
        }
        if (samples == 0) {
            return 0;
        }
        double rms = Math.sqrt(sum / samples);
        double db = 20 * Math.log10(rms + 1e-7);
        return (float) Math.max(0, Math.min(1, (db + 50) / 40));
    }
}
