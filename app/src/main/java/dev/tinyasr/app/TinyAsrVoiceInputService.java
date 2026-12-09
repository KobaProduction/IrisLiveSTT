package dev.tinyasr.app;

import android.Manifest;
import android.content.Context;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.graphics.Color;
import android.graphics.drawable.GradientDrawable;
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
import java.util.Locale;

/** Voice-only Android IME. Live words go straight into the active editor;
 * controls never create a second text field or a physical keyboard. */
public class TinyAsrVoiceInputService extends InputMethodService {
    private TextView errorView;
    private Button record;
    private Button clear;
    private Button cancel;
    private LiveRecognition active;
    private boolean eligible;
    private boolean visible;
    private boolean finishing;
    private InputConnection draftEditor;
    private IncrementalDictation draft;

    /** The separately registered default voice IME stays selected after Stop. */
    protected boolean returnOnStop() { return true; }

    private int dp(int d) { return (int) (d * getResources().getDisplayMetrics().density + .5f); }

    @Override public View onCreateInputView() {
        boolean dark = (getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK)
                == Configuration.UI_MODE_NIGHT_YES;
        int background = dark ? 0xff1d2330 : 0xffedf2fa;
        int foreground = dark ? 0xfff3f6fe : 0xff172335;
        LinearLayout panel = new LinearLayout(this);
        panel.setOrientation(LinearLayout.VERTICAL);
        panel.setPadding(dp(10), dp(10), dp(10), dp(12));
        panel.setBackgroundColor(background);

        LinearLayout row = new LinearLayout(this);
        row.setOrientation(LinearLayout.HORIZONTAL);
        record = action(row, R.string.voice_stop, 1.20f,
                dark ? 0xff9a354e : 0xffb33b55, Color.WHITE,
                () -> { if (active == null) startDictation(); else stopDictation(); });
        clear = action(row, R.string.voice_clear, 1.20f,
                dark ? 0xff334a69 : 0xffd7e5f7, foreground, this::clearField);
        cancel = action(row, R.string.voice_cancel, 1.0f,
                dark ? 0xff343b4b : 0xffe1e6ef, foreground, () -> {
                    cancelDictation(true);
                    returnToKeyboard();
                });
        panel.addView(row);

        errorView = new TextView(this);
        errorView.setTextSize(12);
        errorView.setTextColor(dark ? 0xffffb9b9 : 0xff9b2536);
        errorView.setPadding(dp(6), dp(5), dp(6), 0);
        errorView.setVisibility(View.GONE); // no extra Live/running line
        panel.addView(errorView);
        updateActions();
        return panel;
    }

    private Button action(LinearLayout row, int label, float weight,
                          int background, int foreground, Runnable handler) {
        Button button = new Button(this);
        button.setAllCaps(false);
        button.setText(label);
        button.setTextColor(foreground);
        button.setTextSize(13);
        button.setMinWidth(0);
        button.setMinimumWidth(0);
        button.setMinHeight(dp(52));
        button.setPadding(dp(3), dp(4), dp(3), dp(4));
        GradientDrawable shape = new GradientDrawable();
        shape.setColor(background);
        shape.setCornerRadius(dp(14));
        button.setBackground(shape);
        LinearLayout.LayoutParams params = new LinearLayout.LayoutParams(0, dp(54), weight);
        params.setMargins(dp(3), 0, dp(3), 0);
        row.addView(button, params);
        button.setOnClickListener(v -> handler.run());
        return button;
    }

    private void error(int resource) { error(getString(resource)); }
    private void error(String message) {
        if (errorView == null) return;
        errorView.setText(message);
        errorView.setVisibility(View.VISIBLE);
    }
    private void dismissError() {
        if (errorView != null) errorView.setVisibility(View.GONE);
    }

    private static String displayLanguages(String langs) {
        if (langs == null || langs.isEmpty()) return "";
        String[] parts = langs.split(",");
        if (parts.length > 3) return "AUTO";
        return langs.toUpperCase(Locale.ROOT).replace(',', '/');
    }

    private void updateActions() {
        if (record == null) return;
        record.setEnabled(eligible && !finishing);
        if (active == null) record.setText(R.string.voice_start);
        else if (!finishing) record.setText(R.string.voice_stop);
        clear.setEnabled(eligible && !finishing);
        cancel.setEnabled(true);
    }

    private void stopDictation() {
        if (active == null || finishing) return;
        finishing = true;
        active.stop();
        record.setText(R.string.voice_finishing);
        updateActions();
    }

    /** The microphone is deliberately NOT stopped: native recognition is
     * reset at the next engine-thread boundary while the editor is cleared. */
    private void clearField() {
        if (!eligible || finishing) return;
        InputConnection editor = getCurrentInputConnection();
        if (editor == null) return;
        if (active != null) active.clearTranscript();
        if (draft != null) draft.abandon();
        draft = null;
        draftEditor = null;
        boolean changed;
        editor.beginBatchEdit();
        try {
            changed = VoiceEditorActions.clear(
                    () -> editor.performContextMenuAction(android.R.id.selectAll),
                    () -> editor == getCurrentInputConnection() && editor.commitText("", 1));
        } finally {
            editor.endBatchEdit();
        }
        if (editor == getCurrentInputConnection() && visible) bindDraft(editor);
        if (changed) dismissError();
        else error(R.string.voice_clear_failed);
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
        dismissError();
        if (!eligible) error(R.string.voice_unavailable_editor);
        else if (active == null) startDictation();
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

    private void bindDraft(InputConnection editor) {
        EditorInfo info = getCurrentInputEditorInfo();
        CharSequence selected = editor.getSelectedText(0);
        boolean inline = (selected == null || selected.length() == 0)
                && (info == null || info.initialSelStart == info.initialSelEnd
                    || info.initialSelStart < 0 || info.initialSelEnd < 0);
        draftEditor = editor;
        draft = new IncrementalDictation(new DictationDraft.Editor() {
            @Override public boolean compose(String text) { return editor.setComposingText(text, 1); }
            @Override public boolean commit(String text) { return editor.commitText(text, 1); }
            @Override public void finish() { editor.finishComposingText(); }
            @Override public String beforeCursor(int count) {
                CharSequence before = editor.getTextBeforeCursor(count, 0);
                return before == null ? null : before.toString();
            }
        }, inline);
    }

    private void startDictation() {
        if (!visible || !eligible || active != null || finishing) return;
        if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            error(R.string.voice_permission);
            return;
        }
        final InputConnection editor = getCurrentInputConnection();
        if (editor == null) {
            error(R.string.voice_unavailable_editor);
            return;
        }
        Prefs prefs = new Prefs(this);
        File pack = prefs.systemPack(ModelStore.packs(this));
        final String wanted;
        try {
            wanted = pack == null ? LanguagePolicy.AUTO : prefs.languageSelectionFor(pack);
        } catch (IllegalArgumentException e) {
            error(getString(R.string.error_prefix, e.getMessage()));
            return;
        }
        bindDraft(editor);
        dismissError();
        final LiveRecognition[] holder = new LiveRecognition[1];
        // maxMs=0 and silenceMs=0: voice IME is user-controlled, not 60 s capped.
        holder[0] = new LiveRecognition(this, pack, wanted, 0, 0,
                new LiveRecognition.Listener() {
                    @Override public boolean incremental() { return true; }
                    @Override public void ready(String langs) {
                        if (active == holder[0] && visible && !finishing)
                            record.setText(getString(R.string.voice_stop_languages,
                                    displayLanguages(langs)));
                    }
                    @Override public void text(String delta, String partial) {
                        if (active != holder[0] || !visible) return;
                        if (!sameEditor() || !draft.update(delta, partial)) {
                            cancelDictation(false);
                            error(R.string.voice_editor_changed);
                        }
                    }
                    @Override public void segmentEnded() {
                        if (active != holder[0] || !visible) return;
                        if (!sameEditor() || !draft.segmentEnded()) {
                            cancelDictation(false);
                            error(R.string.voice_editor_changed);
                        }
                    }
                    @Override public void done(String text, String failure, String diagnostic) {
                        if (active != holder[0] || !visible) return;
                        active = null;
                        finishing = false;
                        boolean content = sameEditor() && draft.hasText();
                        boolean inserted = content && draft.finish();
                        releaseDraft(false);
                        updateActions();
                        if (failure != null) {
                            error(getString(R.string.error_prefix, failure));
                        } else if (!content) {
                            error(getString(R.string.live_no_text, diagnostic));
                        } else if (!inserted) {
                            error(R.string.voice_insert_failed);
                        } else {
                            dismissError();
                            if (returnOnStop()) returnToKeyboard();
                        }
                    }
                });
        active = holder[0];
        active.start();
        updateActions();
    }

    private boolean sameEditor() {
        return draft != null && draftEditor != null
                && getCurrentInputConnection() == draftEditor;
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
        finishing = false;
        releaseDraft(explicit);
        updateActions();
    }

    @Override public void onUpdateSelection(int oldSelStart, int oldSelEnd,
            int newSelStart, int newSelEnd, int candidatesStart, int candidatesEnd) {
        super.onUpdateSelection(oldSelStart, oldSelEnd,
                newSelStart, newSelEnd, candidatesStart, candidatesEnd);
        if (active != null && sameEditor() && draft.selectionChanged(oldSelStart,
                oldSelEnd, newSelStart, newSelEnd, candidatesStart, candidatesEnd)) {
            cancelDictation(false);
            if (visible) error(R.string.voice_editor_changed);
        }
    }

    private static boolean permitsDictation(EditorInfo info) {
        if (info == null) return false;
        int kind = info.inputType & InputType.TYPE_MASK_CLASS;
        int variation = info.inputType & InputType.TYPE_MASK_VARIATION;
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
