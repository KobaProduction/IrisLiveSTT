package dev.tinyasr.app;

import android.app.Activity;
import android.os.Handler;
import android.os.Looper;
import android.widget.Toast;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.atomic.AtomicLong;

/** Android OS AudioRecord adapter; Rust owns ASR and transcript state.
 * The old MicCapture provides Android capture arbitration and 16kHz mono PCM.
 * This class is compiled only in the opt-in rustPreview build type. */
final class RustSpeechAudio {
    private final Activity activity;
    private final ExecutorService executor = Executors.newSingleThreadExecutor(
            worker -> new Thread(worker, "koba-rust-microphone"));
    private final Handler main = new Handler(Looper.getMainLooper());
    private final AtomicLong generation = new AtomicLong();
    private final Runnable monitor = this::checkCaptureHealth;
    private MicCapture capture;
    private boolean requested;
    private boolean closed;

    RustSpeechAudio(Activity activity) { this.activity = activity; }

    /** UI-thread only, called from the authoritative Rust snapshot. */
    synchronized void setCapturing(boolean active, long epoch) {
        if (closed) return;
        generation.set(epoch);
        if (active == requested) return;
        requested = active;
        executor.execute(() -> {
            if (active) start();
            else stop();
        });
        main.removeCallbacks(monitor);
        if (active) main.postDelayed(monitor, 700);
    }

    private void start() {
        // The serialized executor always stops the previous AudioRecord first.
        stop();
        MicCapture mic = new MicCapture();
        try {
            mic.start(activity, (pcm, length, level) -> {
                RustSpeechBridge.pushAudio16(pcm, length, generation.get());
            }, muted -> {
                if (muted) main.post(() -> Toast.makeText(activity,
                        "Android temporarily silenced the microphone",
                        Toast.LENGTH_LONG).show());
            });
            synchronized (this) { capture = mic; }
        } catch (SecurityException | IllegalStateException failure) {
            mic.stop();
            RustSpeechBridge.command(11, "AudioRecord failed: " + failure.getClass().getSimpleName());
        }
    }

    private void stop() {
        MicCapture old;
        synchronized (this) {
            old = capture;
            capture = null;
        }
        if (old != null) old.stop();
    }

    private void checkCaptureHealth() {
        MicCapture mic;
        synchronized (this) {
            if (closed || !requested) return;
            mic = capture;
        }
        if (mic != null && !mic.isRunning()) {
            String failure = mic.failure();
            if (failure != null) {
                RustSpeechBridge.command(11, "Audio capture interrupted: " + failure);
                return;
            }
        }
        main.postDelayed(monitor, 700);
    }

    synchronized void close() {
        if (closed) return;
        closed = true;
        requested = false;
        main.removeCallbacks(monitor);
        executor.execute(this::stop);
        executor.shutdown();
    }
}
