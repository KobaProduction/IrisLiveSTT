package dev.tinyasr.app;

import android.Manifest;
import android.content.Context;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.inputmethodservice.InputMethodService;
import android.os.Build;
import android.os.IBinder;
import android.text.InputType;
import android.view.View;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;
import java.io.File;

/** Auxiliary Android voice keyboard: live composing text in the original
 * editor, final commit, then return to the previous input method. */
public class TinyAsrVoiceInputService extends InputMethodService {
    private TextView status;
    private Button record;
    private Button send;
    private Button clear;
    private boolean sendWhenDone;
    private boolean finishing;
    private LiveRecognition active;
    private boolean eligible;
    private boolean visible;
    private InputConnection draftEditor;
    private DictationDraft draft;

    @Override public View onCreateInputView() {
        LinearLayout panel = new LinearLayout(this);
        panel.setOrientation(LinearLayout.VERTICAL);
        int padding = (int) (12 * getResources().getDisplayMetrics().density);
        panel.setPadding(padding, padding, padding, padding);
        boolean dark = (getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK)
                == Configuration.UI_MODE_NIGHT_YES;
        panel.setBackgroundColor(dark ? 0xff202124 : 0xfff1f3f4);
        int foreground = dark ? 0xfff1f3f4 : 0xff202124;
        status = new TextView(this);
        status.setText(R.string.voice_input);
        status.setTextColor(foreground);
        panel.addView(status);
        LinearLayout actions = new LinearLayout(this);
        actions.setOrientation(LinearLayout.HORIZONTAL);
        record = action(actions, R.string.voice_start, () -> {
            if (active == null) startDictation();
            else finishDictation(false);
        });
        send = action(actions, R.string.voice_send, () -> {
            if (active != null) finishDictation(true);
            else if (supportsSend()) sendEditorAction(getCurrentInputConnection());
        });
        panel.addView(actions);
        LinearLayout secondary = new LinearLayout(this);
        secondary.setOrientation(LinearLayout.HORIZONTAL);
        action(secondary, R.string.voice_back, () -> {
            cancelDictation(true);
            returnToKeyboard();
        });
        clear = action(secondary, R.string.voice_clear, this::clearField);
        panel.addView(secondary);
        addKeyboard(panel);
        updateActions();
        return panel;
    }

    /** The auxiliary IME starts immediately. The full keyboard starts on Speak. */
    protected boolean fullKeyboard() { return false; }
    protected void addKeyboard(LinearLayout panel) {}
    protected void setTypingEnabled(boolean enabled) {}

    private Button action(LinearLayout row, int label, Runnable run) {
        Button button = new Button(this);
        button.setText(label);
        button.setAllCaps(false);
        button.setOnClickListener(v -> run.run());
        row.addView(button, new LinearLayout.LayoutParams(0,
                LinearLayout.LayoutParams.WRAP_CONTENT, 1));
        return button;
    }

    private boolean supportsSend() {
        EditorInfo info = getCurrentInputEditorInfo();
        return info != null && (info.imeOptions & EditorInfo.IME_MASK_ACTION)
                == EditorInfo.IME_ACTION_SEND
                && (info.imeOptions & EditorInfo.IME_FLAG_NO_ENTER_ACTION) == 0;
    }

    private boolean sendEditorAction(InputConnection editor) {
        if (editor != null && editor == getCurrentInputConnection() && supportsSend()
                && editor.performEditorAction(EditorInfo.IME_ACTION_SEND)) return true;
        status.setText(R.string.voice_send_unavailable);
        return false;
    }

    private void updateActions() {
        if (record == null) return;
        record.setEnabled(eligible && !finishing);
        send.setText(active == null ? R.string.voice_send_idle : R.string.voice_send);
        send.setEnabled(eligible && supportsSend() && !finishing);
        clear.setEnabled(eligible);
        setTypingEnabled(active == null);
    }

    private void finishDictation(boolean shouldSend) {
        if (active == null || finishing) return;
        finishing = true;
        sendWhenDone = shouldSend && supportsSend();
        active.stop();
        status.setText(R.string.voice_stopping);
        record.setEnabled(false);
        send.setEnabled(false);
    }

    private void clearField() {
        if (!eligible) return;
        InputConnection editor = getCurrentInputConnection();
        cancelDictation(true);
        // Use the editor's standard Select All operation, not a guessed
        // surrounding-text length. If unsupported, leave the field alone.
        if (editor != null && editor == getCurrentInputConnection()
                && VoiceEditorActions.clear(() -> editor.performContextMenuAction(android.R.id.selectAll),
                        () -> editor == getCurrentInputConnection() && editor.commitText("", 1))) {
            status.setText(R.string.voice_input);
        } else {
            status.setText(R.string.voice_clear_failed);
        }
        updateActions();
    }

    @Override public boolean onEvaluateFullscreenMode() { return false; }

    @Override public void onStartInput(EditorInfo attribute, boolean restarting) {
        cancelDictation(false);
        super.onStartInput(attribute, restarting);
        eligible = permitsDictation(attribute);
    }

    @Override public void onStartInputView(EditorInfo info, boolean restarting) {
        super.onStartInputView(info, restarting);
        visible = true;
        eligible = permitsDictation(info);
        if (!eligible) {
            status.setText(R.string.voice_unavailable_editor);
            record.setEnabled(false);
        } else {
            status.setText(R.string.voice_input);
            if (!fullKeyboard() && !restarting && active == null) startDictation();
        }
        updateActions();
    }

    @Override public void onFinishInputView(boolean finishingInput) {
        visible = false;
        cancelDictation(false);
        super.onFinishInputView(finishingInput);
    }

    @Override public void onFinishInput() {
        cancelDictation(false);
        eligible = false;
        super.onFinishInput();
    }

    @Override public void onDestroy() {
        visible = false;
        cancelDictation(false);
        super.onDestroy();
    }

    private void startDictation() {
        if (!visible || !eligible || active != null) return;
        if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            status.setText(R.string.voice_permission);
            return;
        }
        final InputConnection editor = getCurrentInputConnection();
        if (editor == null) {
            status.setText(R.string.voice_unavailable_editor);
            return;
        }
        Prefs prefs = new Prefs(this);
        File pack = prefs.systemPack(ModelStore.packs(this));
        final String wanted;
        try {
            wanted = pack == null ? LanguagePolicy.AUTO : prefs.languageSelectionFor(pack);
        } catch (IllegalArgumentException e) {
            status.setText(getString(R.string.error_prefix, e.getMessage()));
            return;
        }
        // Preserve an existing selection until the user finishes dictating.
        // Normally the cursor is collapsed and composing text is safe to show.
        EditorInfo info = getCurrentInputEditorInfo();
        CharSequence selected = editor.getSelectedText(0);
        boolean inline = (selected == null || selected.length() == 0)
                && (info == null || info.initialSelStart == info.initialSelEnd
                    || info.initialSelStart < 0 || info.initialSelEnd < 0);
        draftEditor = editor;
        draft = new DictationDraft(new DictationDraft.Editor() {
            @Override public boolean compose(String text) { return editor.setComposingText(text, 1); }
            @Override public boolean commit(String text) { return editor.commitText(text, 1); }
            @Override public void finish() { editor.finishComposingText(); }
            @Override public String beforeCursor(int count) {
                CharSequence before = editor.getTextBeforeCursor(count, 0);
                return before == null ? null : before.toString();
            }
        }, inline);
        sendWhenDone = false;
        finishing = false;
        status.setText(R.string.live_starting);
        record.setText(R.string.stop_live);
        final LiveRecognition[] holder = new LiveRecognition[1];
        holder[0] = new LiveRecognition(this, pack, wanted, 60_000, 0,
                new LiveRecognition.Listener() {
                    @Override public void ready(String langs) {
                        if (active == holder[0] && visible && !finishing)
                            status.setText(getString(R.string.live_running, langs));
                    }
                    @Override public void text(String committed, String partial) {
                        if (active != holder[0] || !visible) return;
                        String text = (committed + " " + partial).trim();
                        if (!sameEditor()) {
                            cancelDictation(false);
                            return;
                        }
                        if (!draft.update(text) && !finishing) status.setText(R.string.voice_inline_unavailable);
                    }
                    @Override public void done(String text, String error, String diagnostic) {
                        if (active != holder[0] || !visible) return;
                        boolean shouldSend = sendWhenDone;
                        sendWhenDone = false;
                        finishing = false;
                        active = null;
                        record.setText(R.string.voice_start);
                        updateActions();
                        if (error != null || text.isEmpty()) {
                            releaseDraft(false);
                            status.setText(error != null ? getString(R.string.error_prefix, error)
                                    : getString(R.string.live_no_text, diagnostic));
                            return;
                        }
                        // commitText replaces our composing span; it is not an
                        // additional insertion after the live text.
                        InputConnection editor = draftEditor;
                        status.setText(R.string.voice_input);
                        VoiceEditorActions.Result inserted = VoiceEditorActions.finish(
                                eligible && sameEditor() ? draft : null, text, shouldSend,
                                () -> sendEditorAction(editor));
                        releaseDraft(false);
                        if (inserted == VoiceEditorActions.Result.INSERT_FAILED) {
                            status.setText(R.string.voice_insert_failed);
                            return;
                        }
                        if (inserted == VoiceEditorActions.Result.SEND_FAILED) return;
                        if (!fullKeyboard()) returnToKeyboard();
                    }
                });
        active = holder[0];
        active.start();
        updateActions();
    }

    private boolean sameEditor() {
        return draft != null && draftEditor != null && getCurrentInputConnection() == draftEditor;
    }

    private void releaseDraft(boolean remove) {
        if (sameEditor()) {
            if (remove) draft.cancel();
            else draft.abandon();
        }
        draft = null;
        draftEditor = null;
    }

    private void cancelDictation(boolean explicit) {
        if (active != null) active.cancel();
        active = null;
        sendWhenDone = false;
        finishing = false;
        releaseDraft(explicit);
        if (record != null) {
            record.setText(R.string.voice_start);
            updateActions();
        }
    }

    @Override public void onUpdateSelection(int oldSelStart, int oldSelEnd,
            int newSelStart, int newSelEnd, int candidatesStart, int candidatesEnd) {
        super.onUpdateSelection(oldSelStart, oldSelEnd, newSelStart, newSelEnd,
                candidatesStart, candidatesEnd);
        if (active != null && sameEditor() && draft.selectionChanged(oldSelStart,
                oldSelEnd, newSelStart, newSelEnd, candidatesStart, candidatesEnd)) {
            // The user moved the cursor or the editor dropped composing.
            // Never replace text at the new location.
            cancelDictation(false);
            if (visible && status != null) status.setText(R.string.voice_editor_changed);
        }
    }

    private static boolean permitsDictation(EditorInfo info) {
        if (info == null) return false;
        int kind = info.inputType & InputType.TYPE_MASK_CLASS;
        int variation = info.inputType & InputType.TYPE_MASK_VARIATION;
        // Never start a microphone session in password fields or non-text editors.
        return kind == InputType.TYPE_CLASS_TEXT
                && variation != InputType.TYPE_TEXT_VARIATION_PASSWORD
                && variation != InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD
                && variation != InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD;
    }

    @SuppressWarnings("deprecation")
    protected void returnToKeyboard() {
        InputMethodManager manager = (InputMethodManager) getSystemService(Context.INPUT_METHOD_SERVICE);
        boolean switched = false;
        try {
            if (Build.VERSION.SDK_INT >= 28) {
                switched = switchToPreviousInputMethod();
            } else {
                IBinder token = getWindow().getWindow().getAttributes().token;
                if (token != null && manager != null)
                    switched = manager.switchToLastInputMethod(token);
            }
        } catch (RuntimeException e) {
            ModelStore.log(this, "voice IME return failed: " + e);
        }
        if (!switched && manager != null) manager.showInputMethodPicker();
    }
}
