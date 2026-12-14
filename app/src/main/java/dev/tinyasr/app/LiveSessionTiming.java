package dev.tinyasr.app;

/** User/API stop limits; live dictation itself has no periodic session rollover. */
final class LiveSessionTiming {
    private LiveSessionTiming() {}

    static boolean shouldStop(long maxMs, long silenceMs,
                              long elapsedMs, long quietMs) {
        return (maxMs > 0 && elapsedMs >= maxMs)
                || (silenceMs > 0 && quietMs >= silenceMs);
    }
}
