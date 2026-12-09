package dev.tinyasr.app;

public final class IncrementalDictationTest {
    private static int assertions;
    private static void ok(boolean b, String why) {
        if (!b) throw new AssertionError(why);
        assertions++;
    }
    private static final class Editor implements DictationDraft.Editor {
        String text = "Existing ";
        int cursor = text.length();
        int a = -1, b = -1, commits;
        boolean composing = true;
        @Override public boolean compose(String value) {
            if (!composing) return false;
            replace(value); a = value.isEmpty() ? -1 : cursor - value.length();
            b = value.isEmpty() ? -1 : cursor;
            return true;
        }
        @Override public boolean commit(String value) { replace(value); commits++; a = b = -1; return true; }
        @Override public void finish() { a = b = -1; }
        @Override public String beforeCursor(int count) {
            return text.substring(Math.max(0, cursor-count), cursor);
        }
        void replace(String value) {
            int start = a < 0 ? cursor : a, end = b < 0 ? cursor : b;
            text = text.substring(0,start) + value + text.substring(end);
            cursor = start+value.length();
        }
    }
    public static void main(String[] args) {
        Editor e = new Editor();
        IncrementalDictation d = new IncrementalDictation(e, true);
        ok(d.update("", "прив"),"hypothesis");
        ok(e.text.equals("Existing прив"),"in field");
        ok(d.update("", "привет"),"revision");
        ok(e.text.equals("Existing привет"),"no duplication");
        ok(d.update("Привет", "мир"),"commit and next hypothesis");
        ok(e.text.equals("Existing Привет мир"),"incremental");
        ok(d.update("мир", ""),"second commit");
        ok(e.text.equals("Existing Привет мир"),"same text");
        ok(d.finish(),"finished");
        ok(e.text.equals("Existing Привет мир"),"once only");
        ok(e.commits == 2,"two short commits");

        e = new Editor();
        e.text = "Greeting";
        e.cursor = e.text.length();
        d = new IncrementalDictation(e, true);
        ok(d.update("", "мир"), "word after another word gets separator");
        ok(e.text.equals("Greeting мир"), "cursor-to-word boundary preserved");
        ok(d.update("Мир", ""), "commit after word boundary");
        ok(e.text.equals("Greeting Мир"), "no doubled spaces");

        e = new Editor(); d = new IncrementalDictation(e, true);
        d.update("", "часть");
        d.cancel();
        ok(e.text.equals("Existing "),"cancel drops only composing text");

        e = new Editor(); d = new IncrementalDictation(e, true);
        d.update("слово", "");
        d.update("", "хвост");
        ok(d.finish(),"commit final partial");
        ok(e.text.equals("Existing слово хвост"),"tail preserved");

        e = new Editor(); e.composing = false; d = new IncrementalDictation(e, true);
        ok(d.update("", "черновик"),"fallback when composition unsupported");
        ok(e.text.equals("Existing "),"no preview in unsupported editor");
        d.update("готово", "");
        ok(d.finish(),"final fallback");
        ok(e.text.equals("Existing готово"),"fallback commits once");

        e = new Editor(); d = new IncrementalDictation(e, true);
        d.update("старое", "");
        // Simulates Clear Field: the editor is reset and a fresh dictation
        // state is attached while the microphone remains running.
        e.text = ""; e.cursor = 0;
        d = new IncrementalDictation(e, true);
        ok(d.update("", "новое"),"after clear hypothesis");
        ok(d.update("Новое", ""),"after clear commit");
        ok(e.text.equals("Новое"),"old words do not return");

        e = new Editor(); d = new IncrementalDictation(e, true);
        d.update("", "abc");
        e.cursor = 0;
        ok(d.selectionChanged(11,11,0,0,9,12),"manual cursor movement cancels draft");
        d.abandon();
        ok(!d.update("late", ""),"late output blocked");
        e = new Editor(); d = new IncrementalDictation(e, true);
        ok(d.update("", "предыдущий"), "segment hypothesis");
        ok(d.segmentEnded(), "segment ending without native commit");
        ok(d.update("", "следующий"), "next segment hypothesis");
        ok(d.update("Следующий", ""), "next segment final");
        ok(e.text.equals("Existing предыдущий Следующий"), "segment boundary preserves all text");

        // Pause: the native segment is finalized, the mic is released, but
        // the same editor state survives. Resume adds words after the pause.
        e = new Editor(); d = new IncrementalDictation(e, true);
        ok(d.update("", "Первая"), "pause: provisional words appear");
        ok(d.segmentEnded(), "pause: frozen words kept");
        ok(e.text.equals("Existing Первая"), "pause: text still in editor");
        ok(d.update("", "вторая"), "resume: new partial appears");
        ok(d.update("вторая", ""), "resume: second segment committed");
        ok(e.text.equals("Existing Первая вторая"), "pause and resume: no duplicate");
        ok(d.segmentEnded(), "second pause: text retained");
        ok(d.update("", "третья"), "second resume: new hypothesis");
        ok(d.finish(), "finalize after several pauses");
        ok(e.text.equals("Existing Первая вторая третья"),
                "all segments survive without duplication");

        // Switch between two host fields, preserving visible words in the old
        // field and inserting subsequent speech into the newly focused editor.
        Editor from = new Editor();
        Editor to = new Editor();
        from.text = "First"; from.cursor = from.text.length();
        to.text = "Second"; to.cursor = to.text.length();
        IncrementalDictation oldField = new IncrementalDictation(from, true);
        ok(oldField.update("", "первое"), "old field partial");
        oldField.abandon(); // same handoff used on Android focus switch
        ok(from.text.equals("First первое"), "visible partial preserved on focus change");
        ok(!oldField.update("obsolete", ""), "old editor does not accept late callback");
        IncrementalDictation newField = new IncrementalDictation(to, true);
        ok(newField.update("", "новое"), "new field partial");
        ok(newField.update("Новое", ""), "new field committed");
        ok(to.text.equals("Second Новое"), "new field receives fresh speech");
        ok(from.text.equals("First первое"), "old field unmodified after focus switch");

        e = new Editor(); d = new IncrementalDictation(e, true);
        for (int i = 0; i < 1000; i++) {
            ok(d.update("item", ""), "long dictation increment " + i);
            if (i % 40 == 39) ok(d.segmentEnded(), "long native rollover " + i);
        }
        ok(d.finish(), "long dictation finish");
        ok(e.commits == 1000, "long dictation only short commits");
        ok(e.text.endsWith(" item item item"), "long dictation last segments");
        System.out.println("IncrementalDictation: " + assertions + " checks passed");
    }
}
