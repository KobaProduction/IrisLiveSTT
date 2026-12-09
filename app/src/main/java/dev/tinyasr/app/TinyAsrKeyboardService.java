package dev.tinyasr.app;

import android.text.InputType;
import android.view.KeyEvent;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.widget.Button;
import android.widget.LinearLayout;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;

/** Basic standalone text IME sharing the same voice controller and settings.
 * It remains selected after dictation. No microphone is opened on activation. */
public final class TinyAsrKeyboardService extends TinyAsrVoiceInputService {
    private final List<Button> typingKeys = new ArrayList<>();
    private LinearLayout keys;
    private boolean russian;
    private boolean shift;
    private boolean symbols;
    private boolean typingEnabled = true;

    @Override protected boolean fullKeyboard() { return true; }

    @Override protected void addKeyboard(LinearLayout panel) {
        keys = new LinearLayout(this);
        keys.setOrientation(LinearLayout.VERTICAL);
        panel.addView(keys);
        renderKeys();
    }

    @Override public void onStartInputView(EditorInfo info, boolean restarting) {
        super.onStartInputView(info, restarting);
        if (info != null) {
            int type = info.inputType & InputType.TYPE_MASK_CLASS;
            symbols = type == InputType.TYPE_CLASS_NUMBER || type == InputType.TYPE_CLASS_PHONE;
            shift = false;
        }
        renderKeys();
    }

    @Override protected void setTypingEnabled(boolean enabled) {
        typingEnabled = enabled;
        for (Button key : typingKeys) key.setEnabled(enabled);
    }

    private void renderKeys() {
        if (keys == null) return;
        keys.removeAllViews();
        typingKeys.clear();
        if (symbols && shift) {
            letters("[]{}<>^~_|");
            letters("=€£¥°±§•");
            letters("`\\");
        } else if (symbols) {
            letters("1234567890");
            letters("@#\u0024%&-+()");
            letters("!?:;.,/\\'\"");
        } else if (russian) {
            letters("йцукенгшщзх");
            letters("фывапролджэ");
            letters("ячсмитьбюёъ");
        } else {
            letters("qwertyuiop");
            letters("asdfghjkl");
            letters("zxcvbnm");
        }
        LinearLayout controls = row();
        key(controls, symbols ? "ABC" : "123", 1.2f, () -> {
            symbols = !symbols;
            shift = false;
            renderKeys();
        });
        key(controls, russian ? "RU" : "EN", 1.2f, () -> {
            russian = !russian;
            symbols = false;
            shift = false;
            renderKeys();
        });
        key(controls, symbols ? (shift ? "1/2" : "2/2") : (shift ? "⇧●" : "⇧"), 1f, () -> {
            shift = !shift;
            renderKeys();
        });
        key(controls, "␣", 3f, () -> insert(" "));
        key(controls, ".", 1f, () -> insert("."));
        key(controls, "⌫", 1.3f, this::erase);
        key(controls, "↵", 1.3f, this::enter);
        setTypingEnabled(typingEnabled);
    }

    private LinearLayout row() {
        LinearLayout row = new LinearLayout(this);
        row.setOrientation(LinearLayout.HORIZONTAL);
        keys.addView(row);
        return row;
    }

    private void letters(String letters) {
        LinearLayout row = row();
        for (int i = 0; i < letters.length(); i++) {
            String text = letters.substring(i, i + 1);
            if (shift && !symbols) text = text.toUpperCase(Locale.ROOT);
            final String value = text;
            key(row, value, 1f, () -> {
                insert(value);
                if (shift && !symbols) {
                    shift = false;
                    renderKeys();
                }
            });
        }
    }

    private void key(LinearLayout row, String label, float weight, Runnable run) {
        Button button = new Button(this);
        button.setAllCaps(false);
        button.setText(label);
        button.setTextSize(15);
        button.setMinWidth(0);
        button.setMinimumWidth(0);
        button.setPadding(0, 0, 0, 0);
        button.setOnClickListener(v -> { if (typingEnabled) run.run(); });
        row.addView(button, new LinearLayout.LayoutParams(0,
                (int) (44 * getResources().getDisplayMetrics().density), weight));
        typingKeys.add(button);
    }

    private void insert(String text) {
        InputConnection editor = getCurrentInputConnection();
        if (editor != null) editor.commitText(text, 1);
    }

    private void erase() {
        InputConnection editor = getCurrentInputConnection();
        if (editor == null) return;
        CharSequence selected = editor.getSelectedText(0);
        if (selected != null && selected.length() > 0) editor.commitText("", 1);
        else if (android.os.Build.VERSION.SDK_INT < 24
                || !editor.deleteSurroundingTextInCodePoints(1, 0)) {
            editor.sendKeyEvent(new KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_DEL));
            editor.sendKeyEvent(new KeyEvent(KeyEvent.ACTION_UP, KeyEvent.KEYCODE_DEL));
        }
    }

    private void enter() {
        InputConnection editor = getCurrentInputConnection();
        EditorInfo info = getCurrentInputEditorInfo();
        if (editor == null) return;
        int action = info == null ? EditorInfo.IME_ACTION_NONE
                : info.imeOptions & EditorInfo.IME_MASK_ACTION;
        if (info != null && (info.imeOptions & EditorInfo.IME_FLAG_NO_ENTER_ACTION) == 0
                && action != EditorInfo.IME_ACTION_NONE
                && action != EditorInfo.IME_ACTION_UNSPECIFIED) {
            editor.performEditorAction(action);
        } else {
            editor.commitText("\n", 1);
        }
    }
}
