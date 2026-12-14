package dev.tinyasr.app;

import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.function.Predicate;

/**
 * Lossless, ordered PCM ingress for the dedicated recognizer worker.
 * AudioRecord's reader thread must never wait for ASR queue capacity: the
 * native session can be briefly slower during model work, then drain the FIFO.
 */
final class LiveAudioQueue<T> {
    private final LinkedBlockingQueue<T> queue = new LinkedBlockingQueue<>();
    private final AtomicInteger highWater = new AtomicInteger();

    boolean offer(T value) {
        boolean accepted = queue.offer(value);
        if (accepted) highWater.accumulateAndGet(queue.size(), Math::max);
        return accepted;
    }

    T poll(long timeout, TimeUnit unit) throws InterruptedException {
        return queue.poll(timeout, unit);
    }

    T poll() {
        return queue.poll();
    }

    void clear() {
        queue.clear();
    }

    boolean removeIf(Predicate<? super T> filter) {
        return queue.removeIf(filter);
    }

    int size() {
        return queue.size();
    }

    int highWaterMark() {
        return highWater.get();
    }
}
