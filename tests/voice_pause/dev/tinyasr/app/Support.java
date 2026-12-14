package dev.tinyasr.app;

import android.content.Context;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;

// Fake model and microphone adapters isolate LiveRecognition's actual worker
// logic: the Android SDK and native library are not needed for this test.
final class Prefs {
    Prefs(Context context) {}
    boolean safeMode() { return false; }
    void markInflight(String marker) {}
    void clearInflight() {}
    void cacheAvailableLanguages(java.io.File pack, String[] codes) {}
}

final class ModelStore {
    static boolean hasVad(Context context) { return true; }
    static void log(Context context, String message) {}
}

final class LanguagePolicy {
    static String resolve(String[] langs, String wanted) { return "en"; }
    static String startLanguage(String langs) { return "en"; }
}

final class Engine {
    interface Job { void run(Handle h) throws Exception; }
    interface Handle {
        long models();
        String[] langs();
    }
    interface Callback { void done(String error); }
    private static final Engine SINGLETON = new Engine();
    private static final java.util.concurrent.ExecutorService WORKER =
            java.util.concurrent.Executors.newSingleThreadExecutor(task -> {
                Thread t = new Thread(task, "test-single-native-engine");
                t.setDaemon(true);
                return t;
            });
    static Engine get() { return SINGLETON; }
    void submit(String path, Job job, Callback callback) {
        WORKER.execute(() -> {
            String error = null;
            try {
                job.run(new Handle() {
                    public long models() { return 7; }
                    public String[] langs() { return new String[]{"en"}; }
                });
            } catch (Throwable ex) {
                error = ex.getMessage() == null ? ex.toString() : ex.getMessage();
            }
            callback.done(error);
        });
    }
    static float[] pcm16ToFloat(byte[] pcm16, int length) {
        float[] samples = new float[length / 2];
        java.util.Arrays.fill(samples, 0.1f);
        return samples;
    }
}

final class MicCapture {
    interface Sink { void onChunk(byte[] pcm, int length, float level); }
    interface CaptureStatus { void silenced(boolean muted); }
    static final AtomicInteger starts = new AtomicInteger();
    static final AtomicInteger stops = new AtomicInteger();
    static final AtomicBoolean recording = new AtomicBoolean();
    private volatile boolean running;
    private Thread thread;
    private CaptureStatus captureStatus;
    private static volatile boolean systemMuted;
    static void changeCapturePolicy(boolean silenced) {
        systemMuted = silenced;
    }
    void start(Context context, Sink callback, CaptureStatus status) {
        captureStatus = status;
        if (running) throw new IllegalStateException("cannot restart an active microphone");
        starts.incrementAndGet();
        recording.set(true);
        running = true;
        thread = new Thread(() -> {
            byte[] data = new byte[3200];
            boolean previous = false;
            while (running) {
                boolean muted = systemMuted;
                if (previous != muted && captureStatus != null) {
                    captureStatus.silenced(muted);
                    previous = muted;
                }
                if (!muted) callback.onChunk(data, data.length, 0.6f);
                try { Thread.sleep(12); }
                catch (InterruptedException ignored) { break; }
            }
        }, "test-mic");
        thread.setDaemon(true);
        thread.start();
    }
    String failure() { return null; }
    int source() { return 1; }
    boolean isSilenced() { return systemMuted; }
    void stop() {
        if (!running && thread == null) return;
        running = false;
        if (thread != null) {
            try { thread.join(2000); }
            catch (InterruptedException ex) { Thread.currentThread().interrupt(); }
            thread = null;
        }
        recording.set(false);
        stops.incrementAndGet();
    }
}

final class TinyAsr {
    static final AtomicInteger created = new AtomicInteger();
    static final AtomicInteger freed = new AtomicInteger();
    static final AtomicInteger pushes = new AtomicInteger();
    static int nativePinFast() { return 1; }
    static long nativeSessionNew(long model, String langs, String startLang, int beam) {
        return created.incrementAndGet();
    }
    static String nativeSessionPush(long session, float[] samples, int length) {
        if (session == 0) throw new IllegalStateException("push to closed session");
        boolean silence = length > 0;
        for (float sample : samples) silence &= sample == 0.0f;
        if (silence) return "[]"; // trailing silence at Stop
        return "commit:word" + pushes.incrementAndGet();
    }
    static String nativeSessionFinish(long session) {
        if (session == 0) throw new IllegalStateException("finish closed session");
        return "[]";
    }
    static void nativeSessionFree(long session) {
        if (session == 0) throw new IllegalStateException("free closed session");
        freed.incrementAndGet();
    }
}

final class Transcript {
    interface Sink {
        void commit(String text);
        void partial(String text);
        void language(String lang);
    }
    static boolean dispatch(String event, Sink sink) {
        if (event != null && event.startsWith("commit:")) {
            sink.commit(event.substring("commit:".length()));
            return true;
        }
        return false;
    }
}
