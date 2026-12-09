package dev.tinyasr.app;

/** Owns only the composing text created by this dictation session.
 * The editor must be the same active InputConnection for every operation. */
final class DictationDraft {
    interface Editor {
        boolean compose(String text);
        boolean commit(String text);
        void finish();
        String beforeCursor(int count);
    }

    private final Editor editor;
    private boolean inline;
    private boolean detached;
    private boolean composingReported;
    private int clearedLength;
    private String draft = "";

    DictationDraft(Editor editor, boolean inline) {
        this.editor = editor;
        this.inline = inline;
    }

    /** True when the transcript is represented in the target field. */
    boolean update(String text) {
        if (!inline || detached) return false;
        if (draft.equals(text)) return true;
        if (!atDraft()) {
            abandon();
            return false;
        }
        if (!editor.compose(text)) {
            if (!draft.isEmpty()) abandon();
            else inline = false;
            return false;
        }
        clearedLength = text.isEmpty() ? draft.length() : 0;
        draft = text;
        if (text.isEmpty()) composingReported = false;
        return true;
    }

    boolean commit(String text) {
        if (detached || !atDraft()) {
            abandon();
            return false;
        }
        if (!editor.commit(text)) {
            abandon();
            return false;
        }
        draft = "";
        editor.finish();
        return true;
    }

    /** Explicit Cancel: remove only our uncommitted composing text. */
    void cancel() {
        if (!detached && !draft.isEmpty() && atDraft()) editor.compose("");
        abandon();
    }

    /** Focus changed or editor lost composing support: preserve text already
     * shown in the field and never append a potentially duplicate final result. */
    void abandon() {
        if (!detached && !draft.isEmpty()) editor.finish();
        draft = "";
        detached = true;
    }

    boolean selectionChanged(int oldStart, int oldEnd, int start, int end,
                             int candidatesStart, int candidatesEnd) {
        if (detached || start < 0 || end < 0) return false;
        if (!draft.isEmpty()) {
            if (candidatesStart >= 0 && candidatesEnd >= 0) {
                composingReported = true;
                return start != candidatesEnd || end != candidatesEnd;
            }
            return composingReported || !atDraft();
        }
        // Clearing our own hypothesis moves the cursor backwards. Ignore
        // that expected selection notification, not a genuine cursor move.
        if (clearedLength > 0 && oldStart == oldEnd && start == end
                && oldStart - start == clearedLength) {
            clearedLength = 0;
            return false;
        }
        return oldStart >= 0 && oldEnd >= 0
                && (oldStart != start || oldEnd != end);
    }

    private boolean atDraft() {
        if (draft.isEmpty()) return true;
        String before = editor.beforeCursor(draft.length());
        // Some legitimate editors don't expose surrounding text. Their
        // standard composing API and selection callbacks remain authoritative.
        return before == null || before.endsWith(draft);
    }
}
