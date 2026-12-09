package dev.tinyasr.app;

public final class DictationDraftTest {
    private static final class Editor implements DictationDraft.Editor {
        String text = "Before: ";
        int start = -1;
        int end = -1;
        int cursor = text.length();
        boolean supportsCompose = true;
        boolean exposesSurrounding = true;
        boolean supportsCommit = true;
        int commits;
        @Override public boolean compose(String value) {
            if (!supportsCompose) return false;
            int a = start < 0 ? cursor : start;
            int b = end < 0 ? cursor : end;
            text = text.substring(0, a) + value + text.substring(b);
            cursor = a + value.length();
            start = value.isEmpty() ? -1 : a;
            end = value.isEmpty() ? -1 : cursor;
            return true;
        }
        @Override public boolean commit(String value) {
            if (!supportsCommit) return false;
            int a = start < 0 ? cursor : start;
            int b = end < 0 ? cursor : end;
            text = text.substring(0, a) + value + text.substring(b);
            cursor = a + value.length();
            start = end = -1;
            commits++;
            return true;
        }
        @Override public void finish() { start = end = -1; }
        @Override public String beforeCursor(int count) {
            return exposesSurrounding ? text.substring(Math.max(0, cursor-count), cursor) : null;
        }
    }

    private static void expect(boolean condition, String detail) {
        if (!condition) throw new AssertionError(detail);
    }
    private static void text(Editor e, String expected) {
        expect(expected.equals(e.text), "Expected " + expected + ", got " + e.text);
    }

    public static void main(String[] args) {
        // Partial text appears immediately; revisions replace it; stop commits once.
        Editor e = new Editor();
        DictationDraft d = new DictationDraft(e, true);
        expect(d.update("Прив"), "first partial"); text(e, "Before: Прив");
        expect(d.update("Привет мир"), "revised partial"); text(e, "Before: Привет мир");
        expect(d.commit("Привет, мир!"), "final"); text(e, "Before: Привет, мир!");
        expect(e.commits == 1 && e.start == -1, "one final commit");

        // Explicit cancel removes only dictated text.
        e = new Editor(); d = new DictationDraft(e, true);
        d.update("отмена"); d.cancel(); text(e, "Before: ");
        expect(e.commits == 0, "cancel must not commit");

        // A temporary empty partial clears the old hypothesis.
        e = new Editor(); d = new DictationDraft(e, true);
        d.update("wrong"); int beforeClear = e.cursor;
        expect(d.update(""), "clear"); text(e, "Before: ");
        expect(!d.selectionChanged(beforeClear, beforeClear, e.cursor, e.cursor, -1, -1),
                "own clear selection update");
        d.update("right"); d.commit("right."); text(e, "Before: right.");

        // Unsupported composing: fall back to a single final insertion.
        e = new Editor(); e.supportsCompose = false; d = new DictationDraft(e, true);
        expect(!d.update("preview"), "fallback"); text(e, "Before: ");
        expect(d.commit("final"), "fallback final"); text(e, "Before: final");

        // Selected text / configured fallback: do not touch the editor while previewing.
        e = new Editor(); d = new DictationDraft(e, false);
        expect(!d.update("preview"), "preview only"); d.cancel(); text(e, "Before: ");

        // Changing cursor while composing must not overwrite/append elsewhere.
        e = new Editor(); d = new DictationDraft(e, true); d.update("draft");
        int prev = e.cursor; e.cursor = 0;
        expect(d.selectionChanged(prev, prev, 0, 0, e.start, e.end), "cursor moved");
        d.abandon(); expect(!d.commit("final"), "detached"); text(e, "Before: draft");

        // An external edit invalidates the remembered composing text.
        e = new Editor(); d = new DictationDraft(e, true); d.update("draft");
        e.text = "Elsewhere"; e.cursor = e.text.length(); e.finish();
        expect(!d.update("new"), "external edit"); expect(!d.commit("final"), "no duplicate");
        text(e, "Elsewhere");

        // Surrounding text access is optional on Android.
        e = new Editor(); e.exposesSurrounding = false; d = new DictationDraft(e, true);
        d.update("one"); d.update("two"); d.commit("three"); text(e, "Before: three");

        // Losing a previously reported composing region stops insertion.
        e = new Editor(); d = new DictationDraft(e, true); d.update("draft");
        expect(!d.selectionChanged(8, 8, e.cursor, e.cursor, e.start, e.end), "own selection update");
        expect(d.selectionChanged(e.cursor, e.cursor, e.cursor, e.cursor, -1, -1), "lost composing");
        d.abandon(); expect(!d.commit("final"), "no final on lost span"); text(e, "Before: draft");

        // If a later composing call fails, don't commit another copy.
        e = new Editor(); d = new DictationDraft(e, true); d.update("draft");
        e.supportsCompose = false;
        expect(!d.update("new"), "midstream failure");
        expect(!d.commit("final"), "no duplicate after failure"); text(e, "Before: draft");

        // A rejected final commit preserves the visible draft.
        e = new Editor(); d = new DictationDraft(e, true); d.update("draft");
        e.supportsCommit = false; expect(!d.commit("final"), "commit rejected");
        text(e, "Before: draft");

        // A Stop without Send commits once and never invokes the editor action.
        e = new Editor(); d = new DictationDraft(e, true);
        d.update("partial");
        expect(VoiceEditorActions.finish(d, "final", false, () -> {
            throw new AssertionError("Stop must not send");
        }) == VoiceEditorActions.Result.INSERTED, "stop");
        text(e, "Before: final");

        // Send runs only after the final text has replaced the composing span.
        e = new Editor(); d = new DictationDraft(e, true);
        d.update("draft");
        final Editor sent = e;
        expect(VoiceEditorActions.finish(d, "final", true, () -> {
            text(sent, "Before: final");
            return sent.commits == 1;
        }) == VoiceEditorActions.Result.SENT, "send after commit");

        // A rejected or empty insertion cannot send existing text.
        e = new Editor(); d = new DictationDraft(e, true);
        e.supportsCommit = false;
        VoiceEditorActions.Operation mustNotRun = () -> {
            throw new AssertionError("Must not send without a final commit");
        };
        expect(VoiceEditorActions.finish(d, "final", true, mustNotRun)
                == VoiceEditorActions.Result.INSERT_FAILED, "failed commit");
        expect(VoiceEditorActions.finish(d, "", true, mustNotRun)
                == VoiceEditorActions.Result.INSERT_FAILED, "empty final");
        expect(VoiceEditorActions.finish(null, "final", true, mustNotRun)
                == VoiceEditorActions.Result.INSERT_FAILED, "changed editor");

        // Failed Send preserves the committed text.
        e = new Editor(); d = new DictationDraft(e, true);
        expect(VoiceEditorActions.finish(d, "final", true, () -> false)
                == VoiceEditorActions.Result.SEND_FAILED, "send rejected");
        text(e, "Before: final");

        // Clear never writes to the editor if selecting all was rejected.
        expect(!VoiceEditorActions.clear(() -> false, mustNotRun), "clear unsupported");
        expect(!VoiceEditorActions.clear(() -> true, () -> false), "clear rejected");
        final boolean[] selected = {false};
        expect(VoiceEditorActions.clear(() -> { selected[0] = true; return true; },
                () -> selected[0]), "clear selects first");

        System.out.println("DictationDraft: 11 scenarios; VoiceEditorActions: 9 checks passed");
    }
}
