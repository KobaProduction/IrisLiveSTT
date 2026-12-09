package dev.tinyasr.app;

/** Voice keyboard lifecycle policy. Changing editors never ends the microphone.
 * It is ended only on explicit close, unsupported input or after a genuinely
 * hidden keyboard has remained hidden beyond the brief focus transition. */
final class ImeFocusPolicy {
    static final long VIEW_TRANSITION_GRACE_MS = 850L;
    private ImeFocusPolicy() {}

    static boolean keepRecordingOnFocusChange(boolean newEditorSupportsVoice) {
        return newEditorSupportsVoice;
    }

    static boolean cancelAfterViewHidden(boolean inputViewVisible) {
        return !inputViewVisible;
    }
}
