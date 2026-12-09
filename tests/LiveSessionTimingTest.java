package dev.tinyasr.app;

public final class LiveSessionTimingTest {
    private static int assertions;
    private static void ok(boolean b, String why) {
        if (!b) throw new AssertionError(why);
        assertions++;
    }
    public static void main(String[] args) {
        ok(!LiveSessionTiming.shouldStop(0,0,60_000,60_000),"IME continues at 60 seconds");
        ok(!LiveSessionTiming.shouldStop(0,0,60L*60*60*1000,60L*60*60*1000),
                "IME has no duration or silence timeout after an hour");
        ok(!LiveSessionTiming.shouldStop(60_000,4_000,59_999,3_999),"API before threshold");
        ok(LiveSessionTiming.shouldStop(60_000,4_000,60_000,0),"API time threshold");
        ok(LiveSessionTiming.shouldStop(60_000,4_000,5_000,4_000),"API silence threshold");
        ok(!LiveSessionTiming.shouldRotate(true,44_999,45_000,700),"not yet rotation");
        ok(LiveSessionTiming.shouldRotate(true,45_000,45_000,700),"rotate during continuous IME");
        ok(LiveSessionTiming.shouldRotate(true,90_000,90_000,700),"second rotation");
        ok(!LiveSessionTiming.shouldRotate(false,90_000,45_000,60_000),"third-party API not rotated");
        ok(!LiveSessionTiming.shouldRotate(true,45_000,45_000,0),
                "avoid splitting continuously spoken word exactly on deadline");
        ok(LiveSessionTiming.shouldRotate(true,75_000,45_000,0),
                "force eventual rollover during never-ending speech");
        ok(!LiveSessionTiming.shouldRotate(true,74_999,45_000,0),
                "allow bounded rollover grace period");
        System.out.println("LiveSessionTiming: " + assertions + " checks passed");
    }
}
