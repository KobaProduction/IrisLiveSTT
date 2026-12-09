package dev.tinyasr.app;

/** A screen-on request is scoped to visible, actively capturing UI.
 * It is released promptly on pause, exit, stop, and background transitions. */
final class ScreenAwakePolicy {
    private ScreenAwakePolicy() {}

    static boolean activity(boolean visible, boolean live, boolean liveStopping,
                            boolean noteRecording) {
        return visible && ((live && !liveStopping) || noteRecording);
    }

    static boolean keyboard(boolean visible, boolean editorAllowsVoice,
                            boolean listening, boolean paused) {
        return visible && editorAllowsVoice && listening && !paused;
    }
}
