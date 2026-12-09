package dev.tinyasr.app;

import android.Manifest;
import android.content.Context;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.content.res.ColorStateList;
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
import android.os.Handler;
import android.os.Looper;
import android.os.IBinder;
import android.text.InputType;
import android.view.View;
import android.view.Gravity;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;
import android.widget.ImageButton;
import android.widget.LinearLayout;
import android.widget.TextView;
import java.io.File;
import java.util.Locale;

/** Voice-only Android IME. Live words go straight into the active editor;
 * controls never create a second text field or a physical keyboard. */
public class TinyAsrVoiceInputService extends InputMethodService {
    private TextView errorView;
    private View inputRoot;
    private TextView record;
    private TextView clear;
    private ImageButton cancel;
    private ImageButton settings;
    private ImageButton selectionDelete;
    private VoiceLevelView levelView;
    private LinearLayout settingsPanel;
    private ScrollView settingsScroll;
    private LinearLayout manualChoices;
    private LiveRecognition active;
    private boolean eligible;
    private boolean visible;
    private boolean finishing;
    private final Handler lifecycle = new Handler(Looper.getMainLooper());
    private final Runnable cancelWhenHidden = () -> {
        if (ImeFocusPolicy.cancelAfterViewHidden(visible)) cancelDictation(false);
    };
    private InputConnection draftEditor;
    private IncrementalDictation draft;

    /** The separately registered default voice IME stays selected after Stop. */
    protected boolean returnOnStop() { return true; }

    private int dp(int d) { return (int) (d * getResources().getDisplayMetrics().density + .5f); }

    @Override public View onCreateInputView() {
        boolean dark = (getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK)
                == Configuration.UI_MODE_NIGHT_YES;
        int background = dark ? 0xff1b2029 : 0xffeef2f8;
        int foreground = dark ? 0xfff2f5fc : 0xff1c293c;
        LinearLayout panel = new LinearLayout(this);
        panel.setOrientation(LinearLayout.VERTICAL);
        // Compact input view: keep the entire action row above Android's IME
        // navigation/inset area, including at high display font scaling.
        panel.setPadding(dp(7), dp(2), dp(7), dp(7));
        panel.setBackgroundColor(background);
        inputRoot = panel;

        // Microphone level is above the controls, never below them. Its
        // visibility does not change action button heights or margins.
        levelView = new VoiceLevelView(this, dark ? 0xff88caff : 0xff3665ac,
                dark ? 0xff657288 : 0xff8e9bb0);
        levelView.setContentDescription(getString(R.string.voice_meter));
        LinearLayout.LayoutParams levelParams = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, dp(40));
        levelParams.setMargins(dp(16), 0, dp(16), dp(2));
        panel.addView(levelView, levelParams);
        showMeterState();

        LinearLayout row = new LinearLayout(this);
        row.setOrientation(LinearLayout.HORIZONTAL);
        clear = textAction(row, R.string.voice_clear, 1.24f,
                dark ? 0xff334a69 : 0xffd7e5f7, foreground, this::clearField);
        selectionDelete = iconAction(row, R.drawable.ic_voice_delete_selection,
                R.string.voice_delete_selected, 0.62f,
                dark ? 0xff47394a : 0xffe6dce9, foreground, this::deleteSelectedText);
        selectionDelete.setVisibility(View.GONE);
        record = textAction(row, R.string.voice_pause, 1.85f,
                dark ? 0xff9a354e : 0xffb33b55, Color.WHITE,
                this::togglePause);
        cancel = iconAction(row, R.drawable.ic_voice_close, R.string.voice_close, 0.62f,
                dark ? 0xff343b4b : 0xffe1e6ef, foreground, this::closeVoice);
        settings = iconAction(row, R.drawable.ic_voice_tune, R.string.voice_settings, 0.62f,
                dark ? 0xff343b4b : 0xffe1e6ef, foreground, this::openVoiceSettings);
        // The entire action row is added last: errors and expanded settings
        // grow above it, never shifting the buttons into the system inset.

        settingsPanel = new LinearLayout(this);
        settingsPanel.setOrientation(LinearLayout.VERTICAL);
        settingsPanel.setPadding(dp(16), dp(11), dp(16), dp(12));
        GradientDrawable settingsSurface = new GradientDrawable();
        settingsSurface.setColor(dark ? 0xff293140 : Color.WHITE);
        settingsSurface.setCornerRadius(dp(15));
        settingsSurface.setStroke(dp(1), dark ? 0xff46556b : 0xffd5deeb);
        settingsPanel.setBackground(settingsSurface);
        settingsScroll = new ScrollView(this) {
            @Override protected void onMeasure(int widthSpec, int heightSpec) {
                // The card wraps its contents; never reserve a fixed-height
                // empty strip above the action row on large-screen devices.
                int height = dp(325);
                int mode = View.MeasureSpec.getMode(heightSpec);
                if (mode != View.MeasureSpec.UNSPECIFIED) {
                    height = Math.min(height, View.MeasureSpec.getSize(heightSpec));
                }
                super.onMeasure(widthSpec, View.MeasureSpec.makeMeasureSpec(
                        height, View.MeasureSpec.AT_MOST));
            }
        };
        settingsScroll.setFillViewport(false);
        settingsScroll.setClipToPadding(false);
        settingsScroll.addView(settingsPanel);
        settingsScroll.setVisibility(View.GONE);
        LinearLayout.LayoutParams settingsParams = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        settingsParams.setMargins(dp(5), dp(2), dp(5), dp(3));
        panel.addView(settingsScroll, settingsParams);

        errorView = new TextView(this);
        errorView.setTextSize(12);
        errorView.setMaxLines(3);
        errorView.setEllipsize(android.text.TextUtils.TruncateAt.END);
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

    private void showMeterState() {
        if (levelView == null) return;
        // Preserve the meter slot so toggling it never moves Pause/Clear/Close.
        levelView.setVisibility(new Prefs(this).voiceMeterEnabled() && eligible && active != null
                ? View.VISIBLE : View.INVISIBLE);
        levelView.setListening(active != null && !active.isPaused());
    }

    private void closeVoice() {
        collapseVoiceSettings();
        cancelDictation(true);
        if (returnOnStop()) returnToKeyboard();
        else requestHideSelf(0);
    }

    /** Close expanded settings when the editor regains focus or the user
     * interacts with any ordinary keyboard action. Does not stop the mic. */
    private void collapseVoiceSettings() {
        if (settingsScroll != null && settingsScroll.getVisibility() == View.VISIBLE) {
            settingsScroll.setVisibility(View.GONE);
        }
    }

    /** Preferences change immediately. Auto hides manual choices completely;
     * changing a language affects the next speech session, not the current mic. */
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
        final boolean dark = (getResources().getConfiguration().uiMode
                & Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES;
        final int textColor = dark ? 0xffedf2fc : 0xff1d2b42;
        final int tintColor = dark ? 0xff9ec2fb : 0xff4268a7;
        final ColorStateList tint = ColorStateList.valueOf(tintColor);

        CheckBox meter = new CheckBox(this);
        meter.setText(R.string.voice_meter);
        meter.setTextColor(textColor);
        meter.setButtonTintList(tint);
        meter.setChecked(prefs.voiceMeterEnabled());
        // No extra OK button: the checkbox affects the meter immediately.
        meter.setOnCheckedChangeListener((box, on) -> {
            prefs.setVoiceMeterEnabled(on);
            showMeterState();
        });
        settingsPanel.addView(meter);

        TextView languageTitle = new TextView(this);
        languageTitle.setText(R.string.label_language);
        languageTitle.setTextSize(12);
        languageTitle.setTextColor(dark ? 0xffbfcbdf : 0xff65738a);
        languageTitle.setPadding(dp(3), dp(6), 0, dp(1));
        settingsPanel.addView(languageTitle);

        RadioGroup modes = new RadioGroup(this);
        RadioButton auto = new RadioButton(this);
        auto.setId(View.generateViewId());
        auto.setText(R.string.language_auto);
        auto.setTextColor(textColor);
        auto.setButtonTintList(tint);
        modes.addView(auto);
        RadioButton manual = new RadioButton(this);
        manual.setId(View.generateViewId());
        manual.setText(R.string.language_manual);
        manual.setTextColor(textColor);
        manual.setButtonTintList(tint);
        modes.addView(manual);
        settingsPanel.addView(modes);

        manualChoices = new LinearLayout(this);
        manualChoices.setOrientation(LinearLayout.VERTICAL);
        manualChoices.setPadding(dp(12), 0, 0, 0);
        settingsPanel.addView(manualChoices);
        List<CheckBox> boxes = new ArrayList<>();
        String saved;
        try {
            saved = pack == null ? LanguagePolicy.AUTO : prefs.languageSelectionFor(pack);
        } catch (IllegalArgumentException ex) {
            saved = LanguagePolicy.AUTO;
        }
        final boolean[] populating = {true};
        for (String code : available) {
            CheckBox box = new CheckBox(this);
            Locale locale = Locale.forLanguageTag(code);
            String language = locale.getDisplayLanguage(Locale.getDefault());
            box.setText(language + " (" + code.toUpperCase(Locale.ROOT) + ")");
            box.setTextColor(textColor);
            box.setButtonTintList(tint);
            box.setChecked(LanguagePolicy.codes(saved).contains(code));
            manualChoices.addView(box);
            boxes.add(box);
            box.setOnCheckedChangeListener((view, checked) -> {
                if (populating[0] || pack == null || !manual.isChecked()) return;
                List<String> selected = new ArrayList<>();
                for (int i = 0; i < boxes.size(); i++) {
                    if (boxes.get(i).isChecked()) selected.add(available.get(i));
                }
                if (selected.isEmpty()) {
                    // Manual always requires one language. Restore the last box.
                    Toast.makeText(this, R.string.select_language, Toast.LENGTH_SHORT).show();
                    populating[0] = true;
                    view.setChecked(true);
                    populating[0] = false;
                    return;
                }
                prefs.setLanguageSelection(pack, LanguagePolicy.csv(selected));
                announceLanguageChange();
            });
        }
        if (available.isEmpty()) {
            TextView help = new TextView(this);
            help.setText(R.string.voice_languages_loading);
            help.setTextColor(textColor);
            manualChoices.addView(help);
        }

        modes.setOnCheckedChangeListener((group, selected) -> {
            boolean automatic = selected == auto.getId();
            manualChoices.setVisibility(automatic ? View.GONE : View.VISIBLE);
            settingsScroll.requestLayout();
            if (populating[0] || available.isEmpty() || pack == null) return;
            if (automatic) {
                prefs.setLanguageSelection(pack, LanguagePolicy.AUTO);
                populating[0] = true;
                for (CheckBox box : boxes) box.setChecked(false);
                populating[0] = false;
            } else {
                List<String> previous = LanguagePolicy.codes(prefs.lastManualSelection(pack));
                previous.retainAll(available);
                if (previous.isEmpty()) previous.add(available.get(0));
                populating[0] = true;
                for (int i = 0; i < boxes.size(); i++) {
                    boxes.get(i).setChecked(previous.contains(available.get(i)));
                }
                populating[0] = false;
                prefs.setLanguageSelection(pack, LanguagePolicy.csv(previous));
            }
            announceLanguageChange();
        });
        modes.check(LanguagePolicy.AUTO.equals(saved) ? auto.getId() : manual.getId());
        populating[0] = false;
        auto.setEnabled(!available.isEmpty());
        manual.setEnabled(!available.isEmpty());
        settingsScroll.setVisibility(View.VISIBLE);
    }

    private void announceLanguageChange() {
        if (active != null) {
            Toast.makeText(this, R.string.voice_languages_next_session,
                    Toast.LENGTH_SHORT).show();
        }
    }

    /** Shows a destructive action only for a real selection in the active app. */
    private void updateSelectionAction() {
        if (selectionDelete == null) return;
        InputConnection editor = getCurrentInputConnection();
        CharSequence selected = null;
        try { if (editor != null) selected = editor.getSelectedText(0); }
        catch (RuntimeException ignored) { /* Focus handoff. */ }
        selectionDelete.setVisibility(visible && eligible && selected != null
                && selected.length() > 0 ? View.VISIBLE : View.GONE);
    }

    private void deleteSelectedText() {
        collapseVoiceSettings();
        if (!eligible) return;
        InputConnection editor = getCurrentInputConnection();
        if (editor == null) return;
        // Selection changes and deletion are editing, not Stop/Cancel.
        // Detach only the current composing hypothesis to avoid replacing an
        // unintended range, then continue recording at the same editor.
        if (active != null) handoffDraft(true);
        boolean erased = VoiceEditorActions.deleteSelection(() -> {
            CharSequence selected = editor.getSelectedText(0);
            return editor == getCurrentInputConnection()
                    && selected != null && selected.length() > 0;
        }, () -> editor.commitText("", 1));
        if (!erased) error(R.string.voice_delete_failed);
        else dismissError();
        if (active != null && visible && eligible && editor == getCurrentInputConnection()) {
            bindDraft(editor);
        }
        updateSelectionAction();
    }

    private void updateActions() {
        if (record == null) return;
        record.setEnabled(eligible && !finishing);
        if (active == null) record.setText(R.string.voice_start);
        else if (!finishing) record.setText(active.isPaused()
                ? R.string.voice_resume : R.string.voice_pause);
        boolean dark = (getResources().getConfiguration().uiMode
                & Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES;
        int actionColor = active != null && active.isPaused()
                ? (dark ? 0xff276c66 : 0xff23856f)
                : (dark ? 0xff9a354e : 0xffb33b55);
        record.setBackground(buttonBackground(actionColor));
        clear.setEnabled(eligible && !finishing);
        cancel.setEnabled(true);
        settings.setEnabled(true);
        showMeterState();
        updateSelectionAction();
        if (inputRoot != null) {
            inputRoot.setKeepScreenOn(ScreenAwakePolicy.keyboard(
                    visible, eligible, active != null,
                    active != null && active.isPaused()));
        }
    }

    /** Unlike the old Stop action, Pause never returns to the previous IME.
     * Press again to resume the same dictation in the existing editor. */
    private void togglePause() {
        collapseVoiceSettings();
        if (active == null) {
            startDictation();
        } else if (active.isPaused()) {
            active.resume();
            dismissError();
        } else {
            active.pause();
            if (levelView != null) levelView.setLevel(0f);
        }
        updateActions();
    }

    /** The microphone is deliberately NOT stopped: native recognition is
     * reset at the next engine-thread boundary while the editor is cleared. */
    private void clearField() {
        collapseVoiceSettings();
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

    /** Preserve live capture across app fields. Android calls onFinishInput
     * and onStartInput during a normal focus handoff, so neither ends the mic. */
    @Override public void onStartInput(EditorInfo attribute, boolean restarting) {
        collapseVoiceSettings();
        super.onStartInput(attribute, restarting);
        eligible = permitsDictation(attribute);
        if (active != null) {
            handoffDraft(true);
            if (!ImeFocusPolicy.keepRecordingOnFocusChange(eligible)) {
                cancelDictation(false);
            }
        }
    }

    @Override public void onStartInputView(EditorInfo info, boolean restarting) {
        lifecycle.removeCallbacks(cancelWhenHidden);
        super.onStartInputView(info, restarting);
        visible = true;
        eligible = permitsDictation(info);
        dismissError();
        if (!eligible) {
            cancelDictation(false);
            error(R.string.voice_unavailable_editor);
        } else if (active == null) {
            startDictation();
        } else if (!sameEditor() && getCurrentInputConnection() != null) {
            bindDraft(getCurrentInputConnection());
        }
        updateActions();
        updateSelectionAction();
    }

    @Override public void onFinishInputView(boolean finishingInput) {
        collapseVoiceSettings();
        visible = false;
        if (active != null) handoffDraft(true);
        super.onFinishInputView(finishingInput);
        lifecycle.removeCallbacks(cancelWhenHidden);
        // If this IME is being hidden for real, stop promptly. If Android is
        // merely replacing its editor, the next onStartInputView cancels this.
        lifecycle.postDelayed(cancelWhenHidden, ImeFocusPolicy.VIEW_TRANSITION_GRACE_MS);
    }

    @Override public void onFinishInput() {
        collapseVoiceSettings();
        if (active != null) handoffDraft(true);
        super.onFinishInput();
    }

    @Override public void onDestroy() {
        collapseVoiceSettings();
        visible = false;
        lifecycle.removeCallbacks(cancelWhenHidden);
        cancelDictation(false);
        super.onDestroy();
    }

    /** Stops rendering into the stale editor without stopping the mic.
     * Freezes any previously shown composing hypothesis at its old position,
     * discards stale decoder callbacks and lets the next editor take over. */
    private void handoffDraft(boolean resetNative) {
        if (resetNative && active != null) active.clearTranscript();
        try {
            if (draft != null) draft.abandon();
        } catch (RuntimeException lostEditor) {
            // Some applications invalidate InputConnection before Android
            // notifies an IME about the focus switch. Do not crash or stop
            // the microphone because of the stale editor's cleanup failure.
            ModelStore.log(this, "old editor detached: " + lostEditor);
        } finally {
            draft = null;
            draftEditor = null;
        }
    }

    private void bindDraft(InputConnection editor) {
        EditorInfo info = getCurrentInputEditorInfo();
        CharSequence selected = null;
        try { selected = editor.getSelectedText(0); }
        catch (RuntimeException ignored) { /* Editor already changed. */ }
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
                        if (active == holder[0] && visible) updateActions();
                    }
                    @Override public void paused() {
                        if (active == holder[0] && visible) updateActions();
                    }
                    @Override public void resumed() {
                        if (active == holder[0] && visible) updateActions();
                    }
                    @Override public void captureSilenced(boolean silenced) {
                        if (active != holder[0] || !visible) return;
                        if (silenced && !active.isPaused()) {
                            // Freeze already displayed speech, then reset only
                            // the native short hypothesis. The OS may restore
                            // the mic later without any user action.
                            active.clearTranscript();
                            if (sameEditor() && !draft.segmentEnded()) {
                                InputConnection editor = getCurrentInputConnection();
                                handoffDraft(false);
                                if (editor != null) bindDraft(editor);
                            }
                            error(R.string.voice_microphone_silenced);
                        } else if (errorView != null && getString(R.string.voice_microphone_silenced)
                                .contentEquals(errorView.getText())) dismissError();
                    }
                    @Override public void text(String delta, String partial) {
                        if (active != holder[0] || !visible || !eligible) return;
                        if (!sameEditor()) {
                            InputConnection editor = getCurrentInputConnection();
                            handoffDraft(true);
                            if (editor == null) return;
                            bindDraft(editor);
                            return; // discard text emitted for the old editor
                        }
                        if (!draft.update(delta, partial)) {
                            handoffDraft(true);
                            InputConnection editor = getCurrentInputConnection();
                            if (editor != null) bindDraft(editor);
                        }
                    }
                    @Override public void segmentEnded() {
                        if (active != holder[0] || !visible || !eligible) return;
                        if (sameEditor() && !draft.segmentEnded()) {
                            handoffDraft(true);
                            InputConnection editor = getCurrentInputConnection();
                            if (editor != null) bindDraft(editor);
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
        lifecycle.removeCallbacks(cancelWhenHidden);
        if (active != null) active.cancel();
        active = null;
        finishing = false;
        releaseDraft(explicit);
        if (levelView != null) levelView.setLevel(0f);
        updateActions();
    }

    /** A tap on an already-focused editor often leaves the selection unchanged.
     * Listen for direct editor-click notifications as well as cursor/focus
     * changes. Some WebView editors do not emit this optional legacy callback. */
    @SuppressWarnings("deprecation")
    @Override public void onViewClicked(boolean focusChanged) {
        super.onViewClicked(focusChanged);
        collapseVoiceSettings();
    }

    @Override public void onUpdateSelection(int oldSelStart, int oldSelEnd,
            int newSelStart, int newSelEnd, int candidatesStart, int candidatesEnd) {
        super.onUpdateSelection(oldSelStart, oldSelEnd,
                newSelStart, newSelEnd, candidatesStart, candidatesEnd);
        // Moving the cursor or selecting text is normal editing, not a
        // request to stop voice capture. Keep existing words in place, reset
        // only the short current ASR segment, and write subsequent speech at
        // the cursor's new location.
        boolean moved = oldSelStart != newSelStart || oldSelEnd != newSelEnd;
        if (moved && settingsScroll != null
                && settingsScroll.getVisibility() == View.VISIBLE) {
            collapseVoiceSettings();
        }
        if (active != null && sameEditor() && draft.selectionChanged(oldSelStart,
                oldSelEnd, newSelStart, newSelEnd, candidatesStart, candidatesEnd)) {
            InputConnection editor = getCurrentInputConnection();
            handoffDraft(true);
            if (visible && eligible && editor != null) bindDraft(editor);
        }
        updateSelectionAction();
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
