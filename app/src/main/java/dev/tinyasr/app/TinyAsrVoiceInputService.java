package dev.tinyasr.app;

import android.Manifest;
import android.content.Context;
import android.content.pm.PackageManager;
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

/** Auxiliary Android voice keyboard: preview locally, insert final text in
 * the original editor, and return to the previous input method. */
public final class TinyAsrVoiceInputService extends InputMethodService {
    private TextView status;
    private TextView preview;
    private Button record;
    private Button back;
    private LiveRecognition active;
    private boolean eligible;
    private boolean visible;

    @Override public View onCreateInputView() {
        LinearLayout panel = new LinearLayout(this);
        panel.setOrientation(LinearLayout.VERTICAL);
        int padding = (int) (12 * getResources().getDisplayMetrics().density);
        panel.setPadding(padding, padding, padding, padding);
        status = new TextView(this);
        status.setText(R.string.voice_input);
        panel.addView(status);
        preview = new TextView(this);
        preview.setMaxLines(5);
        preview.setTextIsSelectable(false);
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
            cancelDictation();
            returnToKeyboard();
        });
        actions.addView(back, new LinearLayout.LayoutParams(0,
                LinearLayout.LayoutParams.WRAP_CONTENT, 1));
        panel.addView(actions);
        return panel;
    }

    @Override public boolean onEvaluateFullscreenMode() { return false; }

    @Override public void onStartInput(EditorInfo attribute, boolean restarting) {
        cancelDictation();
        super.onStartInput(attribute, restarting);
        eligible = permitsDictation(attribute);
    }

    @Override public void onStartInputView(EditorInfo info, boolean restarting) {
        super.onStartInputView(info, restarting);
        visible = true;
        eligible = permitsDictation(info);
        if (preview != null) preview.setText("");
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
        cancelDictation();
        super.onFinishInputView(finishingInput);
    }

    @Override public void onFinishInput() {
        cancelDictation();
        eligible = false;
        super.onFinishInput();
    }

    @Override public void onDestroy() {
        visible = false;
        cancelDictation();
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
        String wanted = pack == null ? LanguagePolicy.AUTO : prefs.choiceFor(pack);
        preview.setText("");
        status.setText(R.string.live_starting);
        record.setText(R.string.stop_live);
        final LiveRecognition[] holder = new LiveRecognition[1];
        holder[0] = new LiveRecognition(this, pack, wanted, null, 60_000, 0,
                new LiveRecognition.Listener() {
                    @Override public void ready(String langs) {
                        if (active == holder[0] && visible)
                            status.setText(getString(R.string.live_running, langs));
                    }
                    @Override public void text(String committed, String partial) {
                        if (active == holder[0] && visible)
                            preview.setText((committed + " " + partial).trim());
                    }
                    @Override public void done(String text, String error, String diagnostic) {
                        if (active != holder[0] || !visible) return;
                        active = null;
                        record.setText(R.string.voice_start);
                        record.setEnabled(eligible);
                        if (error != null) {
                            status.setText(getString(R.string.error_prefix, error));
                            return;
                        }
                        if (text.isEmpty()) {
                            status.setText(getString(R.string.live_no_text, diagnostic));
                            return;
                        }
                        // Focus changes cancel active above. Do not write to an editor
                        // that has been replaced while speech recognition was running.
                        if (eligible && getCurrentInputConnection() == editor
                                && editor.commitText(text, 1)) {
                            preview.setText("");
                            returnToKeyboard();
                        } else {
                            preview.setText(text);
                            status.setText(R.string.voice_insert_failed);
                        }
                    }
                });
        active = holder[0];
        active.start();
    }

    private void cancelDictation() {
        if (active != null) active.cancel();
        active = null;
        if (record != null) {
            record.setText(R.string.voice_start);
            record.setEnabled(eligible);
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
