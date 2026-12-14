package dev.tinyasr.app;

/** Keeps the application's editor up to date without replacing an ever-growing
 * transcript on every partial. Each finalized segment is committed once; only
 * the current, short hypothesis remains as composing text. */
final class IncrementalDictation {
    private final DictationDraft.Editor editor;
    private final boolean initialSeparator;
    private boolean inline;
    private boolean committed;
    private boolean invalid;
    private String provisional = "";
    private DictationDraft draft;

    IncrementalDictation(DictationDraft.Editor editor, boolean inline) {
        this.editor = editor;
        this.inline = inline;
        String preceding = null;
        if (inline) {
            try { preceding = editor.beforeCursor(1); }
            catch (RuntimeException ignored) { /* Remote editor is detaching. */ }
        }
        initialSeparator = preceding != null && !preceding.isEmpty()
                && Character.isLetterOrDigit(preceding.codePointBefore(preceding.length()));
        draft = new DictationDraft(editor, inline);
    }

    /** Finalized words since the previous callback, followed by a replaceable hypothesis. */
    boolean update(String delta, String partial) {
        if (invalid) return false;
        if (delta != null && !delta.isEmpty()) {
            String finalized = ((committed || initialSeparator) ? " " : "") + delta;
            if (!draft.commit(finalized)) return invalidate();
            committed = true;
            draft = new DictationDraft(editor, inline);
            provisional = "";
        }
        String next = partial == null || partial.isEmpty() ? ""
                : ((committed || initialSeparator) ? " " : "") + partial;
        if (!next.equals(provisional)) {
            if (inline && !draft.update(next)) {
                // No composing support at the start is an acceptable fallback.
                // If composing text has already appeared, never duplicate it.
                if (!provisional.isEmpty()) return invalidate();
                inline = false;
                draft = new DictationDraft(editor, false);
            }
            provisional = next;
        }
        return true;
    }

    boolean finish() {
        if (invalid) return false;
        if (!provisional.isEmpty()) {
            if (!draft.commit(provisional)) return invalidate();
            committed = true;
            provisional = "";
        }
        return committed;
    }

    /** At an explicit Pause/Stop boundary, finalize only the current tail. */
    boolean segmentEnded() {
        if (invalid) return false;
        if (!provisional.isEmpty() && !finish()) return false;
        draft = new DictationDraft(editor, inline);
        provisional = "";
        return true;
    }

    boolean hasText() { return committed || !provisional.isEmpty(); }

    void abandon() { draft.abandon(); invalid = true; }
    void cancel() { draft.cancel(); invalid = true; }

    boolean selectionChanged(int oldStart, int oldEnd, int start, int end,
                             int candidatesStart, int candidatesEnd) {
        // Cursor moves while nothing is composing are safe: the next hypothesis
        // will start at the new cursor. While composing, respect editor ownership.
        return !invalid && !provisional.isEmpty() && draft.selectionChanged(
                oldStart, oldEnd, start, end, candidatesStart, candidatesEnd);
    }

    private boolean invalidate() { abandon(); return false; }
}
