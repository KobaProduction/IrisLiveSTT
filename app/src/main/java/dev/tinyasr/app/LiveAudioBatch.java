package dev.tinyasr.app;

import java.util.Arrays;

/** Coalesces small microphone reads into TinyASR-sized streaming pushes. */
final class LiveAudioBatch {
    static final int TARGET_SAMPLES = 6_400; // four 100 ms AudioRecord reads; 400 ms at 16 kHz

    private float[] samples = new float[TARGET_SAMPLES];
    private int size;
    private int epoch = -1;

    boolean append(int nextEpoch, float[] pcm) {
        if (epoch != -1 && epoch != nextEpoch) clear();
        epoch = nextEpoch;
        int required = size + pcm.length;
        if (required > samples.length) {
            int capacity = samples.length;
            while (capacity < required) capacity = Math.max(capacity * 2, required);
            samples = Arrays.copyOf(samples, capacity);
        }
        System.arraycopy(pcm, 0, samples, size, pcm.length);
        size = required;
        return size >= TARGET_SAMPLES;
    }

    boolean isEmpty() {
        return size == 0;
    }

    float[] take() {
        float[] result = Arrays.copyOf(samples, size);
        size = 0;
        epoch = -1;
        return result;
    }

    void clear() {
        size = 0;
        epoch = -1;
    }

    int size() {
        return size;
    }

    int epoch() {
        return epoch;
    }
}
