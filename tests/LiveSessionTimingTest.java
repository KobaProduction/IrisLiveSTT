package dev.tinyasr.app;

public final class LiveSessionTimingTest {
    private static int assertions;
    private static void ok(boolean b, String why) {
        if (!b) throw new AssertionError(why);
        assertions++;
    }
    public static void main(String[] args) {
        ok(!LiveSessionTiming.shouldStop(0,0,60_000,60_000), "IME continues at 60 seconds");
        ok(!LiveSessionTiming.shouldStop(0,0,60L*60*60*1000,60L*60*60*1000),
                "user-controlled live dictation has no duration or silence timeout");
        ok(!LiveSessionTiming.shouldStop(60_000,4_000,59_999,3_999), "API before threshold");
        ok(LiveSessionTiming.shouldStop(60_000,4_000,60_000,0), "API time threshold");
        ok(LiveSessionTiming.shouldStop(60_000,4_000,5_000,4_000), "API silence threshold");
        System.out.println("LiveSessionTiming: " + assertions + " checks passed");
    }
}
