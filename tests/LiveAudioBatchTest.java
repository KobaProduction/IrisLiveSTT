package dev.tinyasr.app;

public final class LiveAudioBatchTest {
    private static int assertions;
    private static void ok(boolean b, String why) {
        if (!b) throw new AssertionError(why);
        assertions++;
    }

    public static void main(String[] args) {
        LiveAudioBatch batch = new LiveAudioBatch();
        for (int i = 0; i < 3; i++) {
            ok(!batch.append(7, filled(1_600, i)), "batch flushed before 320 ms");
        }
        ok(batch.append(7, filled(1_600, 3)), "batch did not flush at 400 ms");
        float[] joined = batch.take();
        ok(joined.length == 6_400, "batch length changed");
        for (int i = 0; i < 4; i++) {
            for (int j = i * 1_600; j < (i + 1) * 1_600; j++) {
                ok(joined[j] == i, "batch changed PCM order at sample " + j);
            }
        }

        batch.append(7, filled(900, 1));
        batch.append(8, filled(700, 2)); // a transcript generation change discards the stale tail
        float[] current = batch.take();
        ok(current.length == 700 && current[0] == 2, "stale-generation PCM leaked into the next transcript");
        batch.append(8, filled(100, 3));
        ok(batch.size() == 100, "partial tail was not retained for explicit Stop/flush");
        batch.clear();
        ok(batch.isEmpty(), "batch clear did not discard a stale partial tail");
        System.out.println("LiveAudioBatch: " + assertions + " checks passed");
    }

    private static float[] filled(int length, float value) {
        float[] samples = new float[length];
        java.util.Arrays.fill(samples, value);
        return samples;
    }
}
