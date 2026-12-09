package dev.tinyasr.app;

/** Clear the active application field only when the editor accepts Select All.
 * This deliberately has no control over recording or recognition state. */
final class VoiceEditorActions {
    interface Operation { boolean run(); }
    private VoiceEditorActions() {}

    static boolean clear(Operation selectAll, Operation eraseSelection) {
        return selectAll.run() && eraseSelection.run();
    }
}
