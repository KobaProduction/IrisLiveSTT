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
    }

    private static final AtomicReference<LiveRecognition> ACTIVE = new AtomicReference<>();
    private static final int QUEUE_CAPACITY = 32;
    private static final float VOICE_LEVEL = 0.1f;

    private final Context context;
    private final Context audioContext;
    private final File pack;
    private final String wanted;
    private final String requested;
    private final long maxMs;
    private final long silenceMs;
    private final Listener listener;
    private final Handler ui = new Handler(Looper.getMainLooper());
    private final AtomicInteger dropped = new AtomicInteger();
    private volatile boolean stopping;
    private volatile boolean cancelled;
    private String result = "";
    private String diagnostic = "";

    LiveRecognition(Context context, File pack, String wanted, String requested,
                    long maxMs, long silenceMs, Listener listener) {
        this.context = context.getApplicationContext();
        this.audioContext = context;
        this.pack = pack;
        this.wanted = wanted;
        this.requested = requested;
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
        if (!ACTIVE.compareAndSet(null, this)) {
            ui.post(() -> listener.done("", "Another recognition session is active", ""));
            return;
        }
        Engine.get().submit(pack.getAbsolutePath(), h -> {
            if (stopping) return;
            String langs = requested == null
                    ? LanguagePolicy.resolve(h.langs(), prefs.allowedFor(pack), wanted)
                    : LanguagePolicy.resolveCaller(h.langs(), prefs.allowedFor(pack), wanted, requested);
            prefs.setLangs(pack, LanguagePolicy.csv(LanguagePolicy.allowed(h.langs(), null)));
            ModelStore.log(context, "live start: " + pack.getName() + " langs=" + langs);
            run(h.models(), langs, prefs);
        }, error -> {
            ACTIVE.compareAndSet(this, null);
            if (error != null) ModelStore.log(context, "live failed: " + error);
            ui.post(() -> listener.done(cancelled ? "" : result,
                    cancelled ? null : error, diagnostic));
        });
    }

    void stop() { stopping = true; }
    void cancel() { cancelled = true; stopping = true; }

    private void run(long models, String langs, Prefs prefs) throws Exception {
        ArrayBlockingQueue<Chunk> queue = new ArrayBlockingQueue<>(QUEUE_CAPACITY);
        MicCapture mic = new MicCapture();
        TextSink sink = new TextSink();
        long session = 0;
        int chunks = 0;
        int voiced = 0;
        prefs.markInflight("live " + pack.getName() + " langs=" + langs);
        try {
            TinyAsr.nativePinFast();
            session = TinyAsr.nativeSessionNew(models, langs, LanguagePolicy.startLanguage(langs), 0);
            if (session == 0) throw new IllegalStateException("Could not start recognition session");
            if (stopping) return;
            mic.start(audioContext, (pcm, length, level) -> {
                if (!stopping && !queue.offer(new Chunk(Engine.pcm16ToFloat(pcm, length), level))) {
                    dropped.incrementAndGet();
                }
            });
            ui.post(() -> { if (!cancelled) listener.ready(langs); });
            long start = SystemClock.elapsedRealtime();
            long lastVoice = start;
            while (!stopping && !cancelled) {
                Chunk chunk = queue.poll(100, TimeUnit.MILLISECONDS);
                if (mic.failure() != null) throw new IllegalStateException(mic.failure());
                if (chunk != null) {
                    chunks++;
                    if (chunk.level >= VOICE_LEVEL) {
                        voiced++;
                        lastVoice = SystemClock.elapsedRealtime();
                    }
                    if (sink.apply(TinyAsr.nativeSessionPush(session, chunk.samples, chunk.samples.length))) {
                        lastVoice = SystemClock.elapsedRealtime();
                        publish(sink);
                    }
                }
                long now = SystemClock.elapsedRealtime();
                if ((maxMs > 0 && now - start >= maxMs)
                        || (silenceMs > 0 && now - lastVoice >= silenceMs)) {
                    stopping = true;
                }
            }
            mic.stop();
            if (cancelled) return;
            // Do not discard audio already captured before Stop.
            Chunk chunk;
            while ((chunk = queue.poll()) != null && !cancelled) {
                chunks++;
                if (chunk.level >= VOICE_LEVEL) voiced++;
                sink.apply(TinyAsr.nativeSessionPush(session, chunk.samples, chunk.samples.length));
            }
            if (cancelled) return;
            float[] tail = new float[6400]; // 400 ms silence
            sink.apply(TinyAsr.nativeSessionPush(session, tail, tail.length));
            sink.apply(TinyAsr.nativeSessionFinish(session));
            result = sink.finalText();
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

    private void publish(TextSink sink) {
        String committed = sink.committed.toString();
        String partial = sink.partial;
        ui.post(() -> { if (!cancelled) listener.text(committed, partial); });
    }

    private static final class Chunk {
        final float[] samples;
        final float level;
        Chunk(float[] samples, float level) { this.samples = samples; this.level = level; }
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
