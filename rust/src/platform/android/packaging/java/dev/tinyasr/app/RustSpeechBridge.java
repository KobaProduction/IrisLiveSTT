package dev.tinyasr.app;

/** Thin Android JNI adapter to the next Rust speech client core.
 * This source is intentionally outside app/src/main until the native .so,
 * renderer, Android lifecycle and IME migration have device acceptance. */
public final class RustSpeechBridge {
    private static volatile Runnable updateCallback;

    private RustSpeechBridge() {}

    /** Activity UI observer. Never captures Android View instances here. */
    public static void setUpdateCallback(Runnable callback) {
        updateCallback = callback;
    }

    static {
        System.loadLibrary("iris_live_stt_android");
    }

    public static native boolean open(String filesDir);
    public static native String snapshot();
    public static native long command(int operation, String argument);
    public static native boolean pushAudio(float[] pcm16kMono, long generation);
    public static native boolean pushAudio16(byte[] pcm16kMono, int validBytes, long generation);
    public static native void close();

    /** The native decoder posts only state-change notifications.
     * UI/renderer implementation must dispatch this onto Android's main looper. */
    public static void onNativeUpdate() {
        Runnable listener = updateCallback;
        if (listener != null) listener.run();
    }
}
