package dev.tinyasr.app;

public final class LiveAudioQueueTest {
    private static int assertions;
    private static void ok(boolean b, String why) {
        if (!b) throw new AssertionError(why);
        assertions++;
    }

    public static void main(String[] args) {
        LiveAudioQueue<Integer> queue = new LiveAudioQueue<>();
        final int count = 100_000; // well beyond the former 32-chunk limit
        for (int i = 0; i < count; i++) {
            ok(queue.offer(i), "unbounded FIFO rejected chunk " + i);
        }
        ok(queue.size() == count, "queue did not retain every accepted chunk");
        ok(queue.highWaterMark() == count, "high-water mark missed queued chunks");
        for (int i = 0; i < count; i++) {
            Integer actual = queue.poll();
            ok(actual != null && actual == i, "FIFO order/gap at chunk " + i + ": " + actual);
        }
        ok(queue.poll() == null, "queue was not empty after draining");

        for (int i = 0; i < 10; i++) queue.offer(i);
        queue.removeIf(value -> value < 5);
        for (int i = 5; i < 10; i++) {
            Integer actual = queue.poll();
            ok(actual != null && actual == i, "generation cleanup changed surviving order");
        }
        ok(queue.poll() == null, "generation cleanup left stale chunks");
        System.out.println("LiveAudioQueue: " + assertions + " checks passed");
    }
}
