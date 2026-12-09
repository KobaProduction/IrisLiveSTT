package dev.tinyasr.app;

public final class ImeFocusPolicyTest {
    private static int checks;
    private static void ok(boolean b, String reason) {
        if (!b) throw new AssertionError(reason);
        checks++;
    }
    public static void main(String[] args) {
        ok(ImeFocusPolicy.keepRecordingOnFocusChange(true),
                "switch between normal editors must keep mic");
        ok(!ImeFocusPolicy.keepRecordingOnFocusChange(false),
                "password or non-text editor must stop mic");
        ok(!ImeFocusPolicy.cancelAfterViewHidden(true),
                "new editor view cancels pending shutdown");
        ok(ImeFocusPolicy.cancelAfterViewHidden(false),
                "actually hidden IME stops audio");
        ok(ImeFocusPolicy.VIEW_TRANSITION_GRACE_MS > 0
                && ImeFocusPolicy.VIEW_TRANSITION_GRACE_MS < 1_000,
                "short bounded privacy grace");
        System.out.println("ImeFocusPolicy: " + checks + " checks passed");
    }
}
