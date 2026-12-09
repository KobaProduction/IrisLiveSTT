package dev.tinyasr.app;

import android.content.Context;
import java.io.File;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;

/** Runs the real LiveRecognition worker with synthetic mic/native adapters.
 * Requires no Android emulator, microphone permission or external services. */
public final class VoicePauseIntegrationTest {
    private static int checked;
    private static void ok(boolean condition, String reason) {
        if (!condition) throw new AssertionError(reason);
        checked++;
    }
    private static boolean until(java.util.function.BooleanSupplier ready) throws Exception {
        long deadline = System.currentTimeMillis() + 4500;
        while (System.currentTimeMillis() < deadline) {
            if (ready.getAsBoolean()) return true;
            Thread.sleep(15);
        }
        return false;
    }
    public static void main(String[] args) throws Exception {
        Context app = new Context();
        CountDownLatch ready = new CountDownLatch(1);
        CountDownLatch parked = new CountDownLatch(1);
        CountDownLatch resumed = new CountDownLatch(1);
        CountDownLatch done = new CountDownLatch(1);
        AtomicInteger words = new AtomicInteger();
        AtomicInteger pauseEvents = new AtomicInteger();
        AtomicInteger resumes = new AtomicInteger();
        AtomicInteger errors = new AtomicInteger();
        AtomicInteger mutedEvents = new AtomicInteger();
        AtomicInteger restoredEvents = new AtomicInteger();
        LiveRecognition recognition = new LiveRecognition(app, new File("fake.tzf"),
                "en", 0, 0, new LiveRecognition.Listener() {
            @Override public boolean incremental() { return true; }
            @Override public void ready(String langs) { ready.countDown(); }
            @Override public void text(String delta, String partial) {
                if (!delta.isEmpty()) words.incrementAndGet();
            }
            @Override public void captureSilenced(boolean silenced) {
                if (silenced) mutedEvents.incrementAndGet();
                else restoredEvents.incrementAndGet();
            }
            @Override public void paused() { pauseEvents.incrementAndGet(); parked.countDown(); }
            @Override public void resumed() { resumes.incrementAndGet(); resumed.countDown(); }
            @Override public void done(String result, String error, String diagnostic) {
                if (error != null) errors.incrementAndGet();
                done.countDown();
            }
        });
        recognition.start();
        ok(ready.await(5, TimeUnit.SECONDS), "recognition started");
        ok(until(() -> words.get() >= 5), "text arrives during microphone capture");
        // Android can silence a still-active recorder while screen recording
        // captures the microphone. No words must be injected during that time.
        MicCapture.changeCapturePolicy(true);
        ok(until(() -> mutedEvents.get() == 1), "Android microphone silencing detected");
        int beforeMute = words.get();
        Thread.sleep(150);
        ok(words.get() <= beforeMute + 1, "no active word capture while OS silences microphone");
        MicCapture.changeCapturePolicy(false);
        ok(until(() -> restoredEvents.get() == 1), "microphone restoration detected");
        ok(until(() -> words.get() >= beforeMute + 5), "transcript recovers after screen recorder stops");
        recognition.pause();
        ok(recognition.isPaused(), "pause request reflected by IME");
        ok(parked.await(5, TimeUnit.SECONDS), "pause acknowledged by worker");
        ok(!MicCapture.recording.get(), "microphone actually released on pause");
        int frozen = words.get();
        Thread.sleep(220);
        ok(words.get() == frozen, "no new text while paused");
        recognition.resume();
        ok(!recognition.isPaused(), "resume request reflected by IME");
        ok(resumed.await(5, TimeUnit.SECONDS), "resume acknowledged by worker");
        ok(until(() -> words.get() > frozen + 4), "speech continues after resume");
        ok(MicCapture.starts.get() >= 2, "real microphone starts again");
        ok(pauseEvents.get() == 1 && resumes.get() == 1, "one paused/resumed pair");
        recognition.cancel();
        ok(done.await(5, TimeUnit.SECONDS), "cancel eventually releases worker");
        ok(!MicCapture.recording.get(), "microphone not left recording");
        ok(errors.get() == 0, "no native or mic errors");
        ok(TinyAsr.created.get() == TinyAsr.freed.get(), "native sessions all released");
        ok(MicCapture.starts.get() == MicCapture.stops.get(), "mic starts/stops balanced");

        // The generic controller can also be stopped while parked, without
        // attempting to push audio into a freed native session.
        CountDownLatch secondReady = new CountDownLatch(1);
        CountDownLatch secondPaused = new CountDownLatch(1);
        CountDownLatch secondDone = new CountDownLatch(1);
        LiveRecognition parkedSession = new LiveRecognition(app, new File("fake.tzf"),
                "en", 0, 0, new LiveRecognition.Listener() {
            public boolean incremental() { return true; }
            public void ready(String langs) { secondReady.countDown(); }
            public void text(String delta, String partial) { }
            public void paused() { secondPaused.countDown(); }
            public void done(String text, String error, String diagnostic) {
                if (error != null) errors.incrementAndGet();
                secondDone.countDown();
            }
        });
        parkedSession.start();
        ok(secondReady.await(5, TimeUnit.SECONDS), "second session can start");
        parkedSession.pause();
        ok(secondPaused.await(5, TimeUnit.SECONDS), "second session parked");
        parkedSession.stop();
        ok(secondDone.await(5, TimeUnit.SECONDS), "stopping a parked session completes");
        ok(!MicCapture.recording.get(), "stop does not reacquire paused mic");
        ok(TinyAsr.created.get() == TinyAsr.freed.get(), "no native handle leaked after parked stop");
        ok(MicCapture.starts.get() == MicCapture.stops.get(), "no mic handle leaked after parked stop");
        ok(errors.get() == 0, "no errors when stopping a parked session");
        ok(mutedEvents.get() == 1 && restoredEvents.get() == 1,
                "one muted/restored cycle despite pause and resume");

        // Activity -> IME: the first session is stopping but still owns the
        // single engine thread. Its replacement queues behind it, not rejected.
        CountDownLatch activityReady = new CountDownLatch(1);
        CountDownLatch activityStopped = new CountDownLatch(1);
        CountDownLatch keyboardReady = new CountDownLatch(1);
        CountDownLatch keyboardDone = new CountDownLatch(1);
        AtomicInteger keyboardErrors = new AtomicInteger();
        LiveRecognition activity = new LiveRecognition(app, new File("fake.tzf"),
                "en", 0, 0, new LiveRecognition.Listener() {
            public boolean incremental() { return true; }
            public void ready(String langs) { activityReady.countDown(); }
            public void text(String delta, String part) { }
            public void done(String text, String error, String diagnostic) {
                if (error != null) errors.incrementAndGet();
                activityStopped.countDown();
            }
        });
        activity.start();
        ok(activityReady.await(5, TimeUnit.SECONDS), "activity live starts");
        activity.stop();
        LiveRecognition keyboard = new LiveRecognition(app, new File("fake.tzf"),
                "en", 0, 0, new LiveRecognition.Listener() {
            public boolean incremental() { return true; }
            public void ready(String langs) { keyboardReady.countDown(); }
            public void text(String delta, String part) { }
            public void done(String text, String error, String diagnostic) {
                if (error != null) keyboardErrors.incrementAndGet();
                keyboardDone.countDown();
            }
        });
        keyboard.start();
        ok(activityStopped.await(5, TimeUnit.SECONDS), "activity releases engine");
        ok(keyboardReady.await(5, TimeUnit.SECONDS), "keyboard starts after activity stops");
        ok(keyboardErrors.get() == 0, "keyboard not rejected as competing session");
        keyboard.cancel();
        ok(keyboardDone.await(5, TimeUnit.SECONDS), "keyboard cancellation finishes");
        ok(!MicCapture.recording.get(), "microphone released after handoff");
        ok(TinyAsr.created.get() == TinyAsr.freed.get(), "native handles released after handoff");
        ok(errors.get() == 0, "no activity error during handoff");

        System.out.println("VoicePauseIntegrationTest: " + checked + " checks passed");
    }
}
