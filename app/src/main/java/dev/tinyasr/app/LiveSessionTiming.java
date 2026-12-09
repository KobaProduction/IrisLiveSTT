package dev.tinyasr.app;

/** Pure scheduling rules shared by the live controller and host tests. */
final class LiveSessionTiming {
    static final long STREAM_SEGMENT_MS = 45_000L;
    static final long MAX_ROLLOVER_DELAY_MS = 30_000L;
    static final long ROLLOVER_QUIET_MS = 500L;
    private LiveSessionTiming() {}

    static boolean shouldStop(long maxMs, long silenceMs,
                              long elapsedMs, long quietMs) {
        return (maxMs > 0 && elapsedMs >= maxMs)
                || (silenceMs > 0 && quietMs >= silenceMs);
    }

    static boolean shouldRotate(boolean incremental, long nowMs,
                                long deadlineMs, long quietMs) {
        return incremental && nowMs >= deadlineMs
                && (quietMs >= ROLLOVER_QUIET_MS
                    || nowMs - deadlineMs >= MAX_ROLLOVER_DELAY_MS);
    }
}
