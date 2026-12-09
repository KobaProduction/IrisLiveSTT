package dev.tinyasr.app;
public final class ScreenAwakePolicyTest {
    private static int checked;
    private static void ok(boolean b, String why) { if (!b) throw new AssertionError(why); checked++; }
    public static void main(String[] args) {
        ok(!ScreenAwakePolicy.activity(false, false, false, false), "idle activity may sleep");
        ok(ScreenAwakePolicy.activity(true, true, false, false), "live visible stays awake");
        ok(!ScreenAwakePolicy.activity(true, true, true, false), "stop releases wake request");
        ok(!ScreenAwakePolicy.activity(false, true, false, false), "background releases wake request");
        ok(ScreenAwakePolicy.activity(true, false, false, true), "note recording stays awake");
        ok(!ScreenAwakePolicy.activity(true, false, false, false), "stopped note releases wake request");
        ok(!ScreenAwakePolicy.keyboard(false, true, true, false), "hidden IME may sleep");
        ok(ScreenAwakePolicy.keyboard(true, true, true, false), "active IME requests screen awake");
        ok(!ScreenAwakePolicy.keyboard(true, true, true, true), "paused IME allows sleep");
        ok(!ScreenAwakePolicy.keyboard(true, false, true, false), "password editor cannot hold awake");
        ok(!ScreenAwakePolicy.keyboard(true, true, false, false), "stopped IME releases wake request");
        System.out.println("ScreenAwakePolicy: " + checked + " checks passed");
    }
}
