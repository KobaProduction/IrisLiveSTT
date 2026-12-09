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
public final class TinyAsrVoiceInputService extends InputMethodService {
    private TextView status;
    private TextView preview;
    private Button record;
    private Button back;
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
        preview = new TextView(this);
        preview.setMaxLines(5);
        preview.setTextIsSelectable(false);
        preview.setTextColor(foreground);
        preview.setVisibility(View.GONE);
        panel.addView(preview);
        LinearLayout actions = new LinearLayout(this);
        actions.setOrientation(LinearLayout.HORIZONTAL);
        record = new Button(this);
        record.setText(R.string.voice_start);
        record.setOnClickListener(v -> {
            if (active == null) startDictation();
            else {
                active.stop();
                record.setEnabled(false);
            }
        });
        actions.addView(record, new LinearLayout.LayoutParams(0,
                LinearLayout.LayoutParams.WRAP_CONTENT, 1));
        back = new Button(this);
        back.setText(R.string.voice_back);
        back.setOnClickListener(v -> {
            cancelDictation(true);
            returnToKeyboard();
        });
        actions.addView(back, new LinearLayout.LayoutParams(0,
                LinearLayout.LayoutParams.WRAP_CONTENT, 1));
        panel.addView(actions);
        return panel;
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
        if (preview != null) showPreview("");
        if (!eligible) {
            status.setText(R.string.voice_unavailable_editor);
            record.setEnabled(false);
        } else {
            record.setEnabled(true);
            status.setText(R.string.voice_input);
            if (!restarting && active == null) startDictation();
        }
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
        showPreview("");
        status.setText(R.string.live_starting);
        record.setText(R.string.stop_live);
        final LiveRecognition[] holder = new LiveRecognition[1];
        holder[0] = new LiveRecognition(this, pack, wanted, 60_000, 0,
                new LiveRecognition.Listener() {
                    @Override public void ready(String langs) {
                        if (active == holder[0] && visible)
                            status.setText(getString(R.string.live_running, langs));
                    }
                    @Override public void text(String committed, String partial) {
                        if (active != holder[0] || !visible) return;
                        String text = (committed + " " + partial).trim();
                        if (!sameEditor()) {
                            cancelDictation(false);
                            return;
                        }
                        showPreview(draft.update(text) ? "" : text);
                    }
                    @Override public void done(String text, String error, String diagnostic) {
                        if (active != holder[0] || !visible) return;
                        active = null;
                        record.setText(R.string.voice_start);
                        record.setEnabled(eligible);
                        if (error != null || text.isEmpty()) {
                            releaseDraft(false);
                            status.setText(error != null ? getString(R.string.error_prefix, error)
                                    : getString(R.string.live_no_text, diagnostic));
                            return;
                        }
                        // commitText replaces our composing span; it is not an
                        // additional insertion after the live text.
                        boolean inserted = eligible && sameEditor() && draft.commit(text);
                        releaseDraft(false);
                        if (inserted) {
                            showPreview("");
                            returnToKeyboard();
                        } else {
                            showPreview(text);
                            status.setText(R.string.voice_insert_failed);
                        }
                    }
                });
        active = holder[0];
        active.start();
    }

    private boolean sameEditor() {
        return draft != null && draftEditor != null && getCurrentInputConnection() == draftEditor;
    }

    private void showPreview(String text) {
        if (preview == null) return;
        preview.setText(text);
        preview.setVisibility(text.isEmpty() ? View.GONE : View.VISIBLE);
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
        releaseDraft(explicit);
        if (record != null) {
            record.setText(R.string.voice_start);
            record.setEnabled(eligible);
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
    private void returnToKeyboard() {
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
