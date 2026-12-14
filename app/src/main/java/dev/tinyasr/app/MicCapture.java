package dev.tinyasr.app;

import android.annotation.SuppressLint;
import android.content.Context;
import android.os.Build;
import android.media.AudioFormat;
import android.media.AudioRecord;
import android.media.AudioManager;
import android.media.AudioRecordingConfiguration;
import java.util.List;
import android.media.MediaRecorder;
import android.os.Process;

/**
 * A live capture: the microphone is read on a plain thread and every 100 ms
 * chunk is handed to {@link Sink#onChunk} together with its level. The engine
 * call itself happens on the engine thread; the sink must enqueue promptly and
 * must not discard audio when a native decode takes longer than one read.
 */
public final class MicCapture {

    private static final int RATE = 16000;

    public interface Sink {
        /** pcm is {@code length} bytes of 16 kHz mono PCM16LE; level is 0..1. */
        void onChunk(byte[] pcm, int length, float level);
    }

    /** Optional UI diagnostics: Android can silence a still-running recorder
     * when another app (notably a screen recorder) gets microphone priority. */
    public interface CaptureStatus {
        void silenced(boolean muted);
    }

    private AudioRecord record;
    private AudioManager.AudioRecordingCallback recordingCallback;
    private Thread thread;
    private volatile boolean running;
    private volatile boolean captureSilenced;
    private volatile String failure;
    private int source;

    /** Try the normal recognition source, then MIC if the ROM rejects it. */
    @SuppressLint("MissingPermission")
    public void start(Context context, final Sink sink) {
        start(context, sink, null);
    }

    @SuppressLint("MissingPermission")
    public void start(Context context, final Sink sink, CaptureStatus status) {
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
                if (Build.VERSION.SDK_INT >= 30) {
                    // Opt into concurrent capture eligibility. This does not
                    // override OS privacy/foreground microphone arbitration.
                    AudioRecord.Builder builder = new AudioRecord.Builder()
                            .setAudioSource(candidate)
                            .setAudioFormat(new AudioFormat.Builder()
                                    .setSampleRate(RATE)
                                    .setChannelMask(AudioFormat.CHANNEL_IN_MONO)
                                    .setEncoding(AudioFormat.ENCODING_PCM_16BIT).build())
                            .setBufferSizeInBytes(size)
                            .setPrivacySensitive(false);
                    if (Build.VERSION.SDK_INT >= 31) builder.setContext(context);
                    attempt = builder.build();
                } else {
                    attempt = new AudioRecord(candidate, RATE, AudioFormat.CHANNEL_IN_MONO,
                            AudioFormat.ENCODING_PCM_16BIT, size);
                }
                if (attempt.getState() != AudioRecord.STATE_INITIALIZED)
                    throw new IllegalStateException("microphone unavailable");
                // Android recommends registering the capture callback before
                // startRecording(), otherwise the initial silence transition
                // may not be observable on certain OEM implementations.
                record = attempt;
                source = candidate;
                running = true;
                captureSilenced = false;
                if (Build.VERSION.SDK_INT >= 29 && status != null)
                    registerRecordingObserver(context, attempt, status);
                attempt.startRecording();
                if (attempt.getRecordingState() != AudioRecord.RECORDSTATE_RECORDING)
                    throw new IllegalStateException("microphone did not start");
                if (Build.VERSION.SDK_INT >= 29 && status != null) {
                    try {
                        AudioRecordingConfiguration current = attempt.getActiveRecordingConfiguration();
                        if (current != null) setSilenced(attempt, current.isClientSilenced(), status);
                    } catch (RuntimeException ignored) {
                        // Some OEMs omit this optional diagnostic even when
                        // capture succeeds; never stop a working microphone.
                    }
                }
                break;
            } catch (RuntimeException e) {
                last = e;
                running = false;
                clearRecordingObserver(attempt);
                record = null;
                if (attempt != null) attempt.release();
                if (e instanceof SecurityException) throw e;
            }
        }
        if (record == null) throw new IllegalStateException("microphone unavailable", last);
        final AudioRecord capture = record;
        thread = new Thread(() -> {
            try {
                Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_AUDIO);
                byte[] buf = new byte[Engine.CHUNK_SAMPLES * 2];
                while (running) {
                    int n = capture.read(buf, 0, buf.length);
                    if (n < 0 && running) throw new IllegalStateException("AudioRecord.read: " + n);
                    if (n > 0 && running && !captureSilenced) sink.onChunk(buf, n, level(buf, n));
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

    private void registerRecordingObserver(Context context, AudioRecord capture,
                                          CaptureStatus status) {
        AudioManager.AudioRecordingCallback callback = new AudioManager.AudioRecordingCallback() {
            @Override public void onRecordingConfigChanged(List<AudioRecordingConfiguration> configs) {
                for (AudioRecordingConfiguration config : configs) {
                    if (config.getClientAudioSessionId() == capture.getAudioSessionId()) {
                        setSilenced(capture, config.isClientSilenced(), status);
                        return;
                    }
                }
            }
        };
        try {
            capture.registerAudioRecordingCallback(context.getMainExecutor(), callback);
            recordingCallback = callback;
        } catch (RuntimeException failure) {
            // Some OEMs do not implement callbacks consistently. Continue
            // audio capture without the muted-state diagnostic.
            recordingCallback = null;
        }
    }

    private void clearRecordingObserver(AudioRecord capture) {
        AudioManager.AudioRecordingCallback callback = recordingCallback;
        recordingCallback = null;
        if (capture != null && callback != null && Build.VERSION.SDK_INT >= 29) {
            try { capture.unregisterAudioRecordingCallback(callback); }
            catch (RuntimeException ignored) { }
        }
    }

    private void setSilenced(AudioRecord capture, boolean muted, CaptureStatus status) {
        if (!running || record != capture || captureSilenced == muted) return;
        captureSilenced = muted;
        status.silenced(muted);
    }

    public boolean isSilenced() { return captureSilenced; }
    public String failure() { return failure; }
    public int source() { return source; }
    public boolean isRunning() { return running; }

    public void stop() {
        running = false;
        captureSilenced = false;
        AudioRecord capture = record;
        clearRecordingObserver(capture);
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
