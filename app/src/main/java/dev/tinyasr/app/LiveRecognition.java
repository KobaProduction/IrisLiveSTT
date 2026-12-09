package dev.tinyasr.app;

import android.content.Context;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import java.io.File;
import java.util.concurrent.ArrayBlockingQueue;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicReference;

/**
 * One live recognizer shared by the activity, recognition service and voice IME.
 * The engine thread owns the model and the complete session lifetime; the mic
 * thread only copies PCM into a bounded queue. UI callbacks run on the main thread.
 */
final class LiveRecognition {
    interface Listener {
        void ready(String languages);
        void text(String committed, String partial);
        void done(String text, String error, String diagnostic);
        default boolean incremental() { return false; }
        default void segmentEnded() {}
        default void level(float value) {}
        default void paused() {}
        default void resumed() {}
        default void captureSilenced(boolean silenced) {}
    }

    private static final AtomicReference<LiveRecognition> ACTIVE = new AtomicReference<>();
    private static final int QUEUE_CAPACITY = 32;
    private static final float VOICE_LEVEL = 0.1f;

    private final Context context;
    private final Context audioContext;
    private final File pack;
    private final String wanted;
    private final long maxMs;
    private final long silenceMs;
    private final Listener listener;
    private final Handler ui = new Handler(Looper.getMainLooper());
    private final AtomicInteger dropped = new AtomicInteger();
    private final AtomicInteger epoch = new AtomicInteger();
    private volatile boolean stopping;
    private volatile boolean cancelled;
    private volatile boolean pauseRequested;
    private String result = "";
    private String diagnostic = "";

    LiveRecognition(Context context, File pack, String wanted,
                    long maxMs, long silenceMs, Listener listener) {
        this.context = context.getApplicationContext();
        this.audioContext = context;
        this.pack = pack;
        this.wanted = wanted;
        this.maxMs = maxMs;
        this.silenceMs = silenceMs;
        this.listener = listener;
    }

    void start() {
        Prefs prefs = new Prefs(context);
        if (prefs.safeMode() || pack == null || !ModelStore.hasVad(context)) {
            ui.post(() -> listener.done("", "Configure and enable a model in tinyasr first", ""));
            return;
        }
        // The native engine has one worker and cannot process two model
        // sessions concurrently. A stopping owner's replacement may reserve
        // the next slot: its Engine.submit runs after the old owner finishes.
        // Never preempt an owner that is still actively recording.
        if (!claimSlot()) {
            ui.post(() -> listener.done("", "Another recognition session is active", ""));
            return;
        }
        Engine.get().submit(pack.getAbsolutePath(), h -> {
            if (stopping) return;
            new Prefs(context).cacheAvailableLanguages(pack, h.langs());
            String langs = LanguagePolicy.resolve(h.langs(), wanted);
            ModelStore.log(context, "live start: " + pack.getName() + " langs=" + langs);
            run(h.models(), langs, prefs);
        }, error -> {
            ACTIVE.compareAndSet(this, null);
            if (error != null) ModelStore.log(context, "live failed: " + error);
            ui.post(() -> listener.done(cancelled ? "" : result,
                    cancelled ? null : error, diagnostic));
        });
    }

    private boolean claimSlot() {
        for (;;) {
            LiveRecognition previous = ACTIVE.get();
            if (previous != null && (!previous.stopping || previous == this)) return false;
            if (ACTIVE.compareAndSet(previous, this)) return true;
        }
    }

    void stop() { stopping = true; }
    void cancel() { cancelled = true; stopping = true; }

    /** The voice IME pauses without ending its text session or closing the IME.
     * Only the engine thread may open/close AudioRecord and native sessions. */
    void pause() { pauseRequested = true; }
    void resume() { pauseRequested = false; }
    boolean isPaused() { return pauseRequested; }

    /** Reset the recognizer on its owning thread without stopping the mic. */
    void clearTranscript() { epoch.incrementAndGet(); }

    private void run(long models, String langs, Prefs prefs) throws Exception {
        final boolean incremental = listener.incremental();
        ArrayBlockingQueue<Chunk> queue = new ArrayBlockingQueue<>(QUEUE_CAPACITY);
        MicCapture mic = new MicCapture();
        final long[] lastMeterAt = {0L};
        TextSink sink = new TextSink();
        long session = 0;
        int generation = epoch.get();
        int chunks = 0;
        int voiced = 0;
        prefs.markInflight("live " + pack.getName() + " langs=" + langs);
        try {
            TinyAsr.nativePinFast();
            session = newSession(models, langs);
            if (stopping) return;
            MicCapture.Sink input = (pcm, length, level) -> {
                long now = SystemClock.elapsedRealtime();
                if (incremental && !pauseRequested && now - lastMeterAt[0] >= 75) {
                    lastMeterAt[0] = now;
                    ui.post(() -> { if (!cancelled) listener.level(level); });
                }
                int capturedEpoch = epoch.get();
                if (!stopping && !pauseRequested && !queue.offer(new Chunk(
                        Engine.pcm16ToFloat(pcm, length), level, capturedEpoch))) {
                    dropped.incrementAndGet();
                }
            };
            MicCapture.CaptureStatus captureStatus = silenced -> {
                ModelStore.log(context, "audio capture " +
                        (silenced ? "silenced by Android" : "restored") +
                        " source=" + mic.source());
                ui.post(() -> {
                    if (!cancelled) listener.captureSilenced(silenced);
                });
            };
            mic.start(audioContext, input, captureStatus);
            ui.post(() -> { if (!cancelled) listener.ready(langs); });
            long start = SystemClock.elapsedRealtime();
            long lastVoice = start;
            long nextSegment = start + LiveSessionTiming.STREAM_SEGMENT_MS;
            while (!stopping && !cancelled) {
                if (incremental && pauseRequested) {
                    // A true pause releases AudioRecord instead of silently
                    // processing audio. Drain chunks already captured, then
                    // freeze the current native transcript and retain its text.
                    mic.stop();
                    Chunk waiting;
                    while ((waiting = queue.poll()) != null && !cancelled) {
                        if (waiting.epoch != generation) continue;
                        chunks++;
                        if (waiting.level >= VOICE_LEVEL) voiced++;
                        sink.apply(TinyAsr.nativeSessionPush(session,
                                waiting.samples, waiting.samples.length));
                        publish(sink, generation, true);
                    }
                    if (cancelled) break;
                    sink.apply(TinyAsr.nativeSessionFinish(session));
                    publish(sink, generation, true);
                    endSegment(generation);
                    if (session != 0) TinyAsr.nativeSessionFree(session);
                    session = 0;
                    sink = new TextSink();
                    ui.post(() -> { if (!cancelled) listener.paused(); });

                    // Keep the worker occupied but not the microphone. Resume
                    // with a fresh native session so a long pause cannot inflate
                    // decoder context or create duplicate hypotheses.
                    while (pauseRequested && !stopping && !cancelled) {
                        TimeUnit.MILLISECONDS.sleep(75);
                    }
                    if (stopping || cancelled) break;
                    generation = epoch.get();
                    queue.clear();
                    session = newSession(models, langs);
                    mic.start(audioContext, input, captureStatus);
                    long resumedAt = SystemClock.elapsedRealtime();
                    lastVoice = resumedAt;
                    nextSegment = resumedAt + LiveSessionTiming.STREAM_SEGMENT_MS;
                    ui.post(() -> { if (!cancelled) listener.resumed(); });
                    continue;
                }
                if (epoch.get() != generation) {
                    // Pending callbacks are filtered by epoch in publish().
                    // Native session ownership never leaves the engine thread.
                    generation = epoch.get();
                    final int activeGeneration = generation;
                    queue.removeIf(c -> c.epoch != activeGeneration);
                    if (session != 0) TinyAsr.nativeSessionFree(session);
                    session = 0;
                    sink = new TextSink();
                    session = newSession(models, langs);
                    nextSegment = SystemClock.elapsedRealtime() + LiveSessionTiming.STREAM_SEGMENT_MS;
                    lastVoice = SystemClock.elapsedRealtime();
                }
                Chunk chunk = queue.poll(100, TimeUnit.MILLISECONDS);
                if (mic.failure() != null) throw new IllegalStateException(mic.failure());
                if (chunk != null && chunk.epoch == generation) {
                    chunks++;
                    if (chunk.level >= VOICE_LEVEL) {
                        voiced++;
                        lastVoice = SystemClock.elapsedRealtime();
                    }
                    if (sink.apply(TinyAsr.nativeSessionPush(session, chunk.samples, chunk.samples.length))) {
                        lastVoice = SystemClock.elapsedRealtime();
                        publish(sink, generation, incremental);
                    }
                }
                long now = SystemClock.elapsedRealtime();
                if (LiveSessionTiming.shouldRotate(incremental, now, nextSegment, now - lastVoice) && !stopping) {
                    // Bound native session history for arbitrarily long voice
                    // dictation. The microphone stays open during rollover.
                    sink.apply(TinyAsr.nativeSessionFinish(session));
                    publish(sink, generation, true);
                    endSegment(generation);
                    if (session != 0) TinyAsr.nativeSessionFree(session);
                    session = 0;
                    sink = new TextSink();
                    session = newSession(models, langs);
                    nextSegment = SystemClock.elapsedRealtime() + LiveSessionTiming.STREAM_SEGMENT_MS;
                }
                if (LiveSessionTiming.shouldStop(maxMs, silenceMs, now - start, now - lastVoice)) {
                    stopping = true;
                }
            }
            mic.stop();
            if (cancelled) return;
            // Clear and Stop can race. The most recent Clear always wins.
            if (epoch.get() != generation) {
                generation = epoch.get();
                queue.clear();
                if (session != 0) TinyAsr.nativeSessionFree(session);
                session = 0;
                sink = new TextSink();
                session = newSession(models, langs);
            }
            Chunk chunk;
            while ((chunk = queue.poll()) != null && !cancelled) {
                if (chunk.epoch != generation) continue;
                chunks++;
                if (chunk.level >= VOICE_LEVEL) voiced++;
                sink.apply(TinyAsr.nativeSessionPush(session, chunk.samples, chunk.samples.length));
                if (incremental) publish(sink, generation, true);
            }
            if (cancelled) return;
            if (session != 0) {
                float[] tail = new float[6400]; // 400 ms silence to flush final words
                sink.apply(TinyAsr.nativeSessionPush(session, tail, tail.length));
                sink.apply(TinyAsr.nativeSessionFinish(session));
                publish(sink, generation, incremental);
                if (incremental) endSegment(generation);
            }
            result = incremental ? "" : sink.finalText();
            diagnostic = "chunks=" + chunks + " voiced=" + voiced + " dropped=" + dropped.get()
                    + " source=" + mic.source() + " langs=" + langs;
            ModelStore.log(context, "live end: " + diagnostic + " textChars=" + result.length());
            if (dropped.get() > 0) {
                ModelStore.log(context, "live warning: audio queue overflow");
            }
        } finally {
            mic.stop();
            try {
                if (session != 0) TinyAsr.nativeSessionFree(session);
            } finally {
                prefs.clearInflight();
            }
        }
    }

    private static long newSession(long models, String langs) {
        long h = TinyAsr.nativeSessionNew(models, langs, LanguagePolicy.startLanguage(langs), 0);
        if (h == 0) throw new IllegalStateException("Could not start recognition session");
        return h;
    }

    private void publish(TextSink sink, int generation, boolean incremental) {
        String committed = sink.committed.toString();
        String partial = sink.partial;
        if (incremental) sink.committed.setLength(0);
        ui.post(() -> {
            if (!cancelled && generation == epoch.get()) listener.text(committed, partial);
        });
    }

    private void endSegment(int generation) {
        ui.post(() -> {
            if (!cancelled && generation == epoch.get()) listener.segmentEnded();
        });
    }

    private static final class Chunk {
        final float[] samples;
        final float level;
        final int epoch;
        Chunk(float[] samples, float level, int epoch) {
            this.samples = samples;
            this.level = level;
            this.epoch = epoch;
        }
    }

    private static final class TextSink implements Transcript.Sink {
        final StringBuilder committed = new StringBuilder();
        String partial = "";
        String longestPartial = "";

        boolean apply(String json) throws Exception {
            String previous = partial;
            boolean textActivity = Transcript.dispatch(json, this);
            return textActivity || !previous.equals(partial);
        }

        @Override public void commit(String text) {
            if (committed.length() > 0) committed.append(' ');
            committed.append(text);
            partial = "";
        }
        @Override public void partial(String text) {
            partial = text;
            if (text.length() > longestPartial.length()) longestPartial = text;
        }
        @Override public void language(String lang) {}
        String finalText() {
            return (committed.length() == 0 ? longestPartial : committed.toString()).trim();
        }
    }
}
