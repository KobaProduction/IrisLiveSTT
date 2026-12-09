package dev.tinyasr.app;

/** Editor operations shared by both input methods. Keep destructive and
 * sending actions explicit; never send when a final insertion failed. */
final class VoiceEditorActions {
    interface Operation { boolean run(); }
    enum Result { INSERT_FAILED, INSERTED, SEND_FAILED, SENT }

    private VoiceEditorActions() {}

    static boolean clear(Operation selectAll, Operation eraseSelection) {
        return selectAll.run() && eraseSelection.run();
    }

    static Result finish(DictationDraft draft, String text, boolean send, Operation dispatch) {
        if (draft == null || text.isEmpty() || !draft.commit(text)) return Result.INSERT_FAILED;
        if (!send) return Result.INSERTED;
        return dispatch.run() ? Result.SENT : Result.SEND_FAILED;
    }
}
