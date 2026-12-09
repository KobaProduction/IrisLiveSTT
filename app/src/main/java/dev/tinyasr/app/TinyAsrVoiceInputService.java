package dev.tinyasr.app;

import android.Manifest;
import android.content.Context;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.widget.CheckBox;
import android.widget.RadioGroup;
import android.widget.RadioButton;
import android.widget.Toast;
import android.widget.ScrollView;
import java.util.ArrayList;
import java.util.List;
import android.graphics.Color;
import android.graphics.drawable.GradientDrawable;
import android.inputmethodservice.InputMethodService;
import android.os.Build;
import android.os.IBinder;
import android.text.InputType;
import android.view.View;
import android.view.Gravity;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;
import android.widget.Button;
import android.widget.ImageButton;
import android.widget.LinearLayout;
import android.widget.TextView;
import java.io.File;
import java.util.Locale;

/** Voice-only Android IME. Live words go straight into the active editor;
 * controls never create a second text field or a physical keyboard. */
public class TinyAsrVoiceInputService extends InputMethodService {
    private TextView errorView;
    private TextView record;
    private TextView clear;
    private ImageButton cancel;
    private ImageButton settings;
    private VoiceLevelView levelView;
    private LinearLayout settingsPanel;
    private ScrollView settingsScroll;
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
        // Compact input view: keep the entire action row above Android's IME
        // navigation/inset area, including at high display font scaling.
        panel.setPadding(dp(7), dp(2), dp(7), dp(7));
        panel.setBackgroundColor(background);

        // Microphone level is above the controls, never below them. Its
        // visibility does not change action button heights or margins.
        levelView = new VoiceLevelView(this, dark ? 0xff88caff : 0xff3665ac,
                dark ? 0xff657288 : 0xff8e9bb0);
        levelView.setContentDescription(getString(R.string.voice_meter));
        LinearLayout.LayoutParams levelParams = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, dp(25));
        levelParams.setMargins(dp(24), 0, dp(24), dp(3));
        panel.addView(levelView, levelParams);
        showMeterState();

        LinearLayout row = new LinearLayout(this);
        row.setOrientation(LinearLayout.HORIZONTAL);
        clear = textAction(row, R.string.voice_clear, 1.24f,
                dark ? 0xff334a69 : 0xffd7e5f7, foreground, this::clearField);
        record = textAction(row, R.string.voice_stop, 1.85f,
                dark ? 0xff9a354e : 0xffb33b55, Color.WHITE,
                () -> { if (active == null) startDictation(); else stopDictation(); });
        cancel = iconAction(row, R.drawable.ic_voice_close, R.string.voice_close, 0.62f,
                dark ? 0xff343b4b : 0xffe1e6ef, foreground, this::closeVoice);
        settings = iconAction(row, R.drawable.ic_voice_tune, R.string.voice_settings, 0.62f,
                dark ? 0xff343b4b : 0xffe1e6ef, foreground, this::openVoiceSettings);
        // The entire action row is added last: errors and expanded settings
        // grow above it, never shifting the buttons into the system inset.

        settingsPanel = new LinearLayout(this);
        settingsPanel.setOrientation(LinearLayout.VERTICAL);
        settingsPanel.setPadding(dp(12), dp(12), dp(12), dp(10));
        settingsPanel.setBackgroundColor(dark ? 0xff29374a : 0xffe2eaf5);
        settingsScroll = new ScrollView(this);
        settingsScroll.setFillViewport(false);
        settingsScroll.addView(settingsPanel);
        settingsScroll.setVisibility(View.GONE);
        panel.addView(settingsScroll, new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, dp(228)));

        errorView = new TextView(this);
        errorView.setTextSize(12);
        errorView.setTextColor(dark ? 0xffffb9b9 : 0xff9b2536);
        errorView.setPadding(dp(6), dp(5), dp(6), 0);
        errorView.setVisibility(View.GONE); // no extra Live/running line
        panel.addView(errorView);
        panel.addView(row, new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, dp(48)));
        updateActions();
        return panel;
    }

    /** One shared measured button footprint, including icons. Native Button
     * has theme-dependent insets which previously cropped/misaligned icons. */
    private LinearLayout.LayoutParams actionLayout(float weight) {
        LinearLayout.LayoutParams params = new LinearLayout.LayoutParams(0, dp(48), weight);
        params.setMargins(dp(2), 0, dp(2), 0);
        return params;
    }

    private GradientDrawable buttonBackground(int background) {
        GradientDrawable shape = new GradientDrawable();
        shape.setColor(background);
        shape.setCornerRadius(dp(12));
        return shape;
    }

    private TextView textAction(LinearLayout row, int label, float weight,
                                int background, int foreground, Runnable handler) {
        TextView button = new TextView(this);
        button.setGravity(Gravity.CENTER);
        button.setText(label);
        button.setSingleLine(true);
        button.setEllipsize(android.text.TextUtils.TruncateAt.END);
        button.setTextColor(foreground);
        button.setTextSize(13);
        button.setPadding(dp(4), 0, dp(4), 0);
        button.setBackground(buttonBackground(background));
        button.setClickable(true);
        button.setFocusable(true);
        button.setOnClickListener(v -> handler.run());
        row.addView(button, actionLayout(weight));
        return button;
    }

    private ImageButton iconAction(LinearLayout row, int drawable, int label, float weight,
                                   int background, int foreground, Runnable handler) {
        ImageButton button = new ImageButton(this);
        button.setImageResource(drawable);
        button.setScaleType(android.widget.ImageView.ScaleType.CENTER);
        button.setColorFilter(foreground);
        button.setContentDescription(getString(label));
        button.setPadding(0, 0, 0, 0);
        button.setBackground(buttonBackground(background));
        button.setClickable(true);
        button.setFocusable(true);
        button.setOnClickListener(v -> handler.run());
        row.addView(button, actionLayout(weight));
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

    private void showMeterState() {
        if (levelView == null) return;
        levelView.setVisibility(new Prefs(this).voiceMeterEnabled() && eligible && active != null
                ? View.VISIBLE : View.GONE);
        levelView.setListening(active != null);
    }

    private void closeVoice() {
        cancelDictation(true);
        if (returnOnStop()) returnToKeyboard();
        else requestHideSelf(0);
    }

    /** Inline settings; avoids floating dialogs without an activity window token. */
    private void openVoiceSettings() {
        if (settingsPanel == null) return;
        if (settingsScroll.getVisibility() == View.VISIBLE) {
            settingsScroll.setVisibility(View.GONE);
            return;
        }
        Prefs prefs = new Prefs(this);
        File pack = prefs.systemPack(ModelStore.packs(this));
        List<String> available = prefs.availableLanguages(pack);
        settingsPanel.removeAllViews();
        CheckBox meter = new CheckBox(this);
        meter.setText(R.string.voice_meter);
        meter.setChecked(prefs.voiceMeterEnabled());
        settingsPanel.addView(meter);
        RadioGroup modes = new RadioGroup(this);
        RadioButton auto = new RadioButton(this);
        auto.setId(View.generateViewId());
        auto.setText(R.string.language_auto);
        modes.addView(auto);
        RadioButton manual = new RadioButton(this);
        manual.setId(View.generateViewId());
        manual.setText(R.string.language_manual);
        modes.addView(manual);
        settingsPanel.addView(modes);
        List<CheckBox> boxes = new ArrayList<>();
        String saved;
        try {
            saved = pack == null ? LanguagePolicy.AUTO : prefs.languageSelectionFor(pack);
        } catch (IllegalArgumentException ex) {
            saved = LanguagePolicy.AUTO;
        }
        List<String> enabled = LanguagePolicy.codes(saved);
        for (String code : available) {
            CheckBox box = new CheckBox(this);
            Locale locale = Locale.forLanguageTag(code);
            String language = locale.getDisplayLanguage(Locale.getDefault());
            box.setText(language + " (" + code.toUpperCase(Locale.ROOT) + ")");
            box.setChecked(enabled.contains(code));
            settingsPanel.addView(box);
            boxes.add(box);
        }
        if (available.isEmpty()) {
            TextView help = new TextView(this);
            help.setText(R.string.voice_languages_loading);
            settingsPanel.addView(help);
        }
        Runnable update = () -> {
            boolean automatic = modes.getCheckedRadioButtonId() == auto.getId();
            for (CheckBox box : boxes) {
                box.setEnabled(!automatic);
                if (automatic) box.setChecked(false);
            }
        };
        modes.setOnCheckedChangeListener((group, selected) -> update.run());
        modes.check(LanguagePolicy.AUTO.equals(saved) ? auto.getId() : manual.getId());
        update.run();
        auto.setEnabled(!available.isEmpty());
        manual.setEnabled(!available.isEmpty());
        LinearLayout row = new LinearLayout(this);
        Button dismiss = new Button(this);
        dismiss.setText(android.R.string.cancel);
        dismiss.setAllCaps(false);
        dismiss.setOnClickListener(v -> settingsScroll.setVisibility(View.GONE));
        row.addView(dismiss, new LinearLayout.LayoutParams(0, dp(48), 1));
        Button save = new Button(this);
        save.setText(android.R.string.ok);
        save.setAllCaps(false);
        save.setOnClickListener(v -> {
            String selection = null;
            if (pack != null && !available.isEmpty()) {
                List<String> selected = new ArrayList<>();
                for (int i = 0; i < boxes.size(); i++) {
                    if (boxes.get(i).isChecked()) selected.add(available.get(i));
                }
                try {
                    selection = LanguagePolicy.selectionForMode(
                            modes.getCheckedRadioButtonId() == auto.getId(), selected);
                } catch (IllegalArgumentException ex) {
                    Toast.makeText(this, R.string.select_language, Toast.LENGTH_SHORT).show();
                    return;
                }
            }
            prefs.setVoiceMeterEnabled(meter.isChecked());
            if (selection != null) prefs.setLanguageSelection(pack, selection);
            showMeterState();
            settingsScroll.setVisibility(View.GONE);
            if (selection != null && active != null) {
                Toast.makeText(this, R.string.voice_languages_next_session,
                        Toast.LENGTH_SHORT).show();
            }
        });
        row.addView(save, new LinearLayout.LayoutParams(0, dp(48), 1));
        settingsPanel.addView(row);
        settingsScroll.setVisibility(View.VISIBLE);
    }

    private void updateActions() {
        if (record == null) return;
        record.setEnabled(eligible && !finishing);
        if (active == null) record.setText(R.string.voice_start);
        else if (!finishing) record.setText(R.string.voice_stop);
        clear.setEnabled(eligible && !finishing);
        cancel.setEnabled(true);
        settings.setEnabled(true);
        showMeterState();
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
                    @Override public void level(float normalized) {
                        if (active == holder[0] && visible && levelView != null)
                            levelView.setLevel(normalized);
                    }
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
        if (levelView != null) levelView.setLevel(0f);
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
