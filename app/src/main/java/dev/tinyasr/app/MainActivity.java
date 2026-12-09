package dev.tinyasr.app;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.provider.Settings;
import android.text.TextUtils;
import android.text.method.LinkMovementMethod;
import android.util.Log;
import android.view.View;
import android.view.WindowManager;
import android.widget.ArrayAdapter;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.Spinner;
import android.widget.TextView;
import android.widget.Toast;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.atomic.AtomicBoolean;
import java.net.UnknownHostException;

public class MainActivity extends Activity {

    private static final String TAG = "tinyasr";

    private static final int REQ_PICK = 1001;
    private static final int REQ_MIC = 1002;
    private static final int REQ_MIC_LIVE = 1005;
    private static final int REQ_MIC_IME = 1006;
    private static final int REQ_IMPORT = 1003;
    private static final int REQ_SAVE = 1004;

    private final ExecutorService io = Executors.newSingleThreadExecutor();
    private final Handler ui = new Handler(Looper.getMainLooper());
    private final WavRecorder recorder = new WavRecorder();
    private final List<File> packFiles = new ArrayList<>();

    private Spinner packView;
    private Button pickView;
    private Button recView;
    private Button liveView;
    private Button importView;
    private Button saveView;
    private Button shareView;
    private Button copyView;
    private Button clearResultView;
    private Button sttView;
    private Button languageView;
    private Button voiceImeView;
    private Button removeView;
    private Button logView;
    private Button enableView;
    private Button updateView;
    private File downloadedUpdate;
    private boolean updateBusy;
    private AlertDialog updateDialog;
    private TextView updateDialogMessage;
    private ProgressBar updateDialogProgress;
    private final AtomicBoolean updateCancelled = new AtomicBoolean();
    private ProgressBar progress;
    private TextView statusView;
    private TextView outView;
    private TextView partialView;
    private TextView metaView;
    private TextView hintView;

    private volatile boolean live;
    private LiveRecognition liveRecognition;
    private boolean liveStopping;
    private boolean activityVisible;
    private File interruptedWav;

    private Prefs prefs;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_main);

        prefs = new Prefs(this);

        packView = findViewById(R.id.pack);
        pickView = findViewById(R.id.pick);
        recView = findViewById(R.id.rec);
        liveView = findViewById(R.id.live);
        importView = findViewById(R.id.importBtn);
        saveView = findViewById(R.id.saveBtn);
        shareView = findViewById(R.id.shareBtn);
        copyView = findViewById(R.id.copy);
        clearResultView = findViewById(R.id.clearResultBtn);
        sttView = findViewById(R.id.sttBtn);
        languageView = findViewById(R.id.languageBtn);
        voiceImeView = findViewById(R.id.voiceImeBtn);
        removeView = findViewById(R.id.removeBtn);
        logView = findViewById(R.id.logBtn);
        enableView = findViewById(R.id.enableBtn);
        updateView = findViewById(R.id.updateBtn);
        progress = findViewById(R.id.prog);
        statusView = findViewById(R.id.status);
        outView = findViewById(R.id.out);
        partialView = findViewById(R.id.partial);
        metaView = findViewById(R.id.meta);
        hintView = findViewById(R.id.hint);
        requireViews();

        if (prefs.lastText().isEmpty()) {
            outView.setText(getString(R.string.empty_state));
        } else {
            outView.setText(prefs.lastText());
        }
        metaView.setText(prefs.lastMeta());

        // A native crash cannot be caught in-process. The marker is written with
        // commit() right before entering the engine and cleared right after, so
        // one still being there means the previous process died inside it.
        String inflight = prefs.takeInflight();
        if (inflight != null) {
            int crashes = prefs.bumpCrash(inflight);
            prefs.setSafeMode(crashes >= 2);
            ModelStore.log(this, "previous run died during: " + inflight);
        }

        pickView.setOnClickListener(v -> pickAudio());
        recView.setOnClickListener(v -> toggleRecording());
        liveView.setOnClickListener(v -> toggleLive());
        importView.setOnClickListener(v -> importModels());
        saveView.setOnClickListener(v -> saveText());
        shareView.setOnClickListener(v -> shareText());
        copyView.setOnClickListener(v -> copyResult());
        clearResultView.setOnClickListener(v -> clearResult());
        logView.setOnClickListener(v -> copyLog());
        removeView.setOnClickListener(v -> confirmRemoveModels());
        enableView.setOnClickListener(v -> enableModels());
        sttView.setOnClickListener(v -> openSttSettings());
        languageView.setOnClickListener(v -> chooseLanguages());
        voiceImeView.setOnClickListener(v -> openVoiceImeSettings());
        updateView.setOnClickListener(v -> checkForUpdates());

        packView.setOnItemSelectedListener(new SimpleItemSelected() {
            @Override
            public void onItemSelected(int position) {
                if (position >= 0 && position < packFiles.size()) {
                    File pack = packFiles.get(position);
                    prefs.setSystemPack(pack);
                    showLanguageSelection(pack);
                }
            }
        });

        hintView.setMovementMethod(LinkMovementMethod.getInstance());

        if (prefs.safeMode()) {
            statusView.setText(R.string.safe_mode_status);
            enableView.setVisibility(View.VISIBLE);
        } else if (prefs.lastCrash() != null) {
            statusView.setText(getString(R.string.crashed_before, prefs.lastCrash()));
        }

        updateButtons();
        io.execute(() -> {
            try {
                ModelStore.installBundled(this);
            } catch (Throwable t) {
                Log.e(TAG, "bundled model install failed", t);
            }
            ui.post(this::refreshModels);
        });
        handleShareIntent(getIntent());
    }

    /** Live in the activity owns the mic only while this Activity is visible.
     * When another app opens, release both the mic and native session so the
     * voice keyboard can acquire the same engine without competing streams. */
    @Override protected void onStart() {
        super.onStart();
        activityVisible = true;
        updateScreenAwake();
        File pending = interruptedWav;
        if (pending != null) {
            interruptedWav = null;
            if (pending.exists() && pending.length() > 44) {
                new AlertDialog.Builder(this)
                        .setTitle(R.string.recording_interrupted_title)
                        .setMessage(R.string.recording_interrupted_message)
                        .setNegativeButton(android.R.string.cancel, null)
                        .setPositiveButton(R.string.transcribing, (dialog, button) -> transcribe(pending))
                        .show();
            }
        }
    }

    @Override protected void onStop() {
        activityVisible = false;
        if (live && liveRecognition != null) {
            // Persist completed words even if process is killed before final
            // decoder callback. Never keep a microphone session in background.
            String committed = outView.getText().toString();
            if (!committed.isEmpty()) prefs.setLastResult(committed, getString(R.string.meta_live));
            stopLive();
        }
        if (recorder.isRecording()) {
            File wav = recorder.stop();
            if (wav != null && wav.exists() && wav.length() > 44) interruptedWav = wav;
            statusView.setText(R.string.recording_interrupted_status);
            updateButtons();
        }
        updateScreenAwake();
        super.onStop();
    }

    /** Activity-only Android FLAG_KEEP_SCREEN_ON; no service or global power
     * permission is requested. The flag is cleared promptly on Stop/exit. */
    private void updateScreenAwake() {
        boolean awake = ScreenAwakePolicy.activity(activityVisible, live, liveStopping,
                recorder.isRecording());
        if (awake) getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        else getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        handleShareIntent(intent);
    }

    // --- model management ----------------------------------------------------

    /** UI thread: rebuild the pack list. Never touches the engine. */
    private void refreshModels() {
        List<File> packs = ModelStore.packs(this);
        packFiles.clear();
        packFiles.addAll(packs);

        List<String> labels = new ArrayList<>();
        for (File f : packs) {
            labels.add(f.getName() + "  (" + String.format(Locale.US, "%.1f MB", f.length() / 1048576.0) + ")");
        }
        File previous = prefs.systemPack(packs);
        packView.setAdapter(new ArrayAdapter<>(this,
                android.R.layout.simple_spinner_dropdown_item, labels));
        if (previous != null) packView.setSelection(packs.indexOf(previous));

        if (packs.isEmpty()) {
            languageView.setText(R.string.language_auto);
            statusView.setText(ModelStore.hasVad(this)
                    ? R.string.status_no_packs
                    : R.string.status_no_models);
            updateButtons();
            return;
        }
        if (!ModelStore.hasVad(this)) {
            statusView.setText(R.string.status_no_vad);
            updateButtons();
            return;
        }
        statusView.setText(ModelStore.describe(this));
        showLanguageSelection(packs.get(Math.max(0, packView.getSelectedItemPosition())));
        updateButtons();
    }

    private String languageName(String code) {
        Locale locale = Locale.forLanguageTag(code.replace('_', '-'));
        String name = locale.getDisplayName(locale);
        if (name.isEmpty()) return code;
        return name.substring(0, 1).toUpperCase(locale) + name.substring(1);
    }

    private void showLanguageSelection(File pack) {
        if (pack == null) return;
        String selection;
        try {
            selection = prefs.languageSelectionFor(pack);
        } catch (IllegalArgumentException e) {
            languageView.setText(R.string.select_language);
            return;
        }
        if (LanguagePolicy.AUTO.equals(selection)) {
            languageView.setText(R.string.language_auto);
        } else {
            List<String> names = new ArrayList<>();
            for (String code : LanguagePolicy.codes(selection)) names.add(languageName(code));
            languageView.setText(TextUtils.join(" + ", names));
        }
    }

    /** Auto and explicit languages are mutually exclusive in one dialog. */
    private void chooseLanguages() {
        File pack = selectedPack();
        if (pack == null || prefs.safeMode() || !ModelStore.hasVad(this)) return;
        setBusy(true, getString(R.string.loading_pack, pack.getName()));
        Engine.get().submit(pack.getAbsolutePath(), h -> {
            String[] actual = h.langs().clone();
            prefs.cacheAvailableLanguages(pack, actual);
            List<String> choices = LanguagePolicy.allowed(actual, null);
            ui.post(() -> {
                if (isFinishing() || isDestroyed()) return;
                setBusy(false, null);
                String saved;
                try {
                    saved = prefs.languageSelectionFor(pack);
                } catch (IllegalArgumentException e) {
                    saved = "";
                }
                List<String> enabled = LanguagePolicy.codes(saved);
                android.widget.LinearLayout panel = new android.widget.LinearLayout(this);
                panel.setOrientation(android.widget.LinearLayout.VERTICAL);
                int pad = (int) (20 * getResources().getDisplayMetrics().density);
                panel.setPadding(pad, 0, pad, 0);
                android.widget.RadioGroup modes = new android.widget.RadioGroup(this);
                android.widget.RadioButton auto = new android.widget.RadioButton(this);
                auto.setId(View.generateViewId());
                auto.setText(R.string.language_auto);
                android.widget.RadioButton manual = new android.widget.RadioButton(this);
                manual.setId(View.generateViewId());
                manual.setText(R.string.language_manual);
                modes.addView(auto);
                modes.addView(manual);
                panel.addView(modes);
                List<android.widget.CheckBox> boxes = new ArrayList<>();
                List<String> lastManual = new ArrayList<>(enabled);
                android.widget.LinearLayout manualChoices = new android.widget.LinearLayout(this);
                manualChoices.setOrientation(android.widget.LinearLayout.VERTICAL);
                panel.addView(manualChoices);
                for (String code : choices) {
                    android.widget.CheckBox box = new android.widget.CheckBox(this);
                    box.setText(languageName(code) + " (" + code + ")");
                    box.setChecked(enabled.contains(code));
                    boxes.add(box);
                    manualChoices.addView(box);
                }
                Runnable updateMode = () -> {
                    boolean automatic = modes.getCheckedRadioButtonId() == auto.getId();
                    manualChoices.setVisibility(automatic ? View.GONE : View.VISIBLE);
                    if (automatic) {
                        lastManual.clear();
                        for (int i = 0; i < boxes.size(); i++) {
                            if (boxes.get(i).isChecked()) lastManual.add(choices.get(i));
                            boxes.get(i).setChecked(false);
                        }
                    } else {
                        boolean any = false;
                        for (android.widget.CheckBox box : boxes) any |= box.isChecked();
                        if (!any) {
                            List<String> previous = new ArrayList<>(lastManual);
                            if (previous.isEmpty()) previous.addAll(
                                    LanguagePolicy.codes(prefs.lastManualSelection(pack)));
                            previous.retainAll(choices);
                            if (previous.isEmpty()) previous.add(choices.get(0));
                            for (int i = 0; i < boxes.size(); i++) {
                                boxes.get(i).setChecked(previous.contains(choices.get(i)));
                            }
                        }
                    }
                };
                modes.setOnCheckedChangeListener((group, id) -> updateMode.run());
                modes.check(LanguagePolicy.AUTO.equals(saved) ? auto.getId() : manual.getId());
                updateMode.run();
                android.widget.ScrollView scroll = new android.widget.ScrollView(this);
                scroll.addView(panel);
                AlertDialog dialog = new AlertDialog.Builder(this)
                        .setTitle(R.string.label_language)
                        .setView(scroll)
                        .setNegativeButton(android.R.string.cancel, null)
                        .setPositiveButton(android.R.string.ok, null).create();
                dialog.setOnShowListener(d -> dialog.getButton(AlertDialog.BUTTON_POSITIVE)
                        .setOnClickListener(v -> {
                            List<String> selected = new ArrayList<>();
                            for (int i = 0; i < choices.size(); i++) {
                                if (boxes.get(i).isChecked()) selected.add(choices.get(i));
                            }
                            String selection;
                            try {
                                selection = LanguagePolicy.selectionForMode(
                                        modes.getCheckedRadioButtonId() == auto.getId(), selected);
                            } catch (IllegalArgumentException e) {
                                toast(R.string.select_language);
                                return;
                            }
                            prefs.setLanguageSelection(pack, selection);
                            prefs.setSystemPack(pack);
                            showLanguageSelection(pack);
                            dialog.dismiss();
                        }));
                dialog.show();
            });
        }, error -> {
            if (error != null) ui.post(() -> fail(error));
        });
    }

    private void confirmRemoveModels() {
        new AlertDialog.Builder(this)
                .setTitle(R.string.remove_models)
                .setMessage(R.string.remove_models_message)
                .setNegativeButton(android.R.string.cancel, null)
                .setPositiveButton(R.string.remove, (d, w) -> {
                    Engine.get().unload(null);
                    ModelStore.clear(this);
                    prefs.clearCrashState();
                    enableView.setVisibility(View.GONE);
                    refreshModels();
                    toast(R.string.models_removed);
                })
                .show();
    }

    private void enableModels() {
        prefs.clearCrashState();
        enableView.setVisibility(View.GONE);
        statusView.setText(R.string.models_enabled);
        updateButtons();
    }

    private void importModels() {
        Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
        intent.addCategory(Intent.CATEGORY_OPENABLE);
        intent.setType("*/*");
        intent.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true);
        startActivityForResult(intent, REQ_IMPORT);
    }

    // --- audio in ------------------------------------------------------------

    private void pickAudio() {
        Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
        intent.addCategory(Intent.CATEGORY_OPENABLE);
        intent.setType("audio/*");
        startActivityForResult(intent, REQ_PICK);
    }

    private void toggleRecording() {
        if (recorder.isRecording()) {
            File wav = recorder.stop();
            updateScreenAwake();
            updateButtons();
            if (wav != null && wav.length() > 44) {
                transcribe(wav);
            } else {
                setBusy(false, getString(R.string.recording_empty));
            }
            return;
        }
        if (!hasMic(this)) {
            requestPermissions(new String[]{android.Manifest.permission.RECORD_AUDIO}, REQ_MIC);
            return;
        }
        startRecording();
    }

    private void startRecording() {
        try {
            recorder.start(new File(getCacheDir(), "rec.wav"));
            outView.setText("");
            partialView.setText("");
            metaView.setText("");
            statusView.setText(R.string.recording);
            updateScreenAwake();
            updateButtons();
        } catch (Throwable t) {
            Log.e(TAG, "record failed", t);
            fail(messageOf(t));
        }
    }

    @Override
    public void onRequestPermissionsResult(int requestCode, String[] permissions, int[] grantResults) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults);
        boolean granted = grantResults.length > 0
                && grantResults[0] == android.content.pm.PackageManager.PERMISSION_GRANTED;
        if (requestCode == REQ_MIC_IME) {
            if (granted) openVoiceImeSettings();
            else fail(getString(R.string.mic_denied));
            return;
        }
        if (requestCode == REQ_MIC_LIVE) {
            if (granted) {
                startLive();
            } else {
                fail(getString(R.string.mic_denied));
            }
            return;
        }
        if (requestCode == REQ_MIC) {
            if (granted) {
                startRecording();
            } else {
                fail(getString(R.string.mic_denied));
            }
        }
    }

    // --- live streaming ------------------------------------------------------

    private void toggleLive() {
        if (live) {
            stopLive();
            return;
        }
        if (!hasMic(this)) {
            requestPermissions(new String[]{android.Manifest.permission.RECORD_AUDIO}, REQ_MIC_LIVE);
            return;
        }
        startLive();
    }

    private void startLive() {
        final File pack = selectedPack();
        if (pack == null || prefs.safeMode()) {
            fail(getString(prefs.safeMode() ? R.string.err_safe_mode : R.string.err_no_pack));
            return;
        }
        if (live) return;
        final String wanted;
        try {
            wanted = prefs.languageSelectionFor(pack);
        } catch (IllegalArgumentException e) {
            fail(e.getMessage());
            return;
        }
        outView.setText("");
        partialView.setText("");
        live = true;
        liveStopping = false;
        updateScreenAwake();
        setBusy(true, getString(R.string.live_starting));
        prefs.setSystemPack(pack);
        liveRecognition = new LiveRecognition(this, pack, wanted, 0, 0,
                new LiveRecognition.Listener() {
                    @Override public void ready(String langs) {
                        if (!isDestroyed() && !liveStopping)
                            statusView.setText(getString(R.string.live_running, langs));
                    }
                    @Override public void text(String committed, String partial) {
                        if (isDestroyed()) return;
                        outView.setText(committed);
                        partialView.setText(partial);
                        clearResultView.setEnabled(true);
                    }
                    @Override public void done(String text, String error, String diagnostic) {
                        live = false;
                        liveStopping = false;
                        liveRecognition = null;
                        updateScreenAwake();
                        if (isDestroyed()) return;
                        if (error != null) {
                            fail(error);
                            return;
                        }
                        onResult(text, getString(R.string.meta_live));
                        if (text.isEmpty() && !diagnostic.isEmpty())
                            statusView.setText(getString(R.string.live_no_text, diagnostic));
                    }
                });
        liveRecognition.start();
    }

    private void stopLive() {
        if (liveRecognition != null && !liveStopping) {
            liveStopping = true;
            liveRecognition.stop();
            updateScreenAwake();
            updateButtons();
        }
    }

    // --- transcription -------------------------------------------------------

    private File selectedPack() {
        if (packFiles.isEmpty()) {
            return null;
        }
        int pos = Math.max(0, Math.min(packFiles.size() - 1, packView.getSelectedItemPosition()));
        return packFiles.get(pos);
    }

    private void transcribe(File audio) {
        if (prefs.safeMode()) {
            fail(getString(R.string.err_safe_mode));
            return;
        }
        final File pack = selectedPack();
        if (pack == null) {
            fail(getString(R.string.err_no_pack));
            return;
        }
        final String wanted;
        try {
            wanted = prefs.languageSelectionFor(pack);
        } catch (IllegalArgumentException e) {
            fail(e.getMessage());
            return;
        }
        setBusy(true, getString(R.string.loading_pack, pack.getName()));
        Engine.get().submit(pack.getAbsolutePath(), h -> {
            final String langs = LanguagePolicy.resolve(h.langs(), wanted);
            prefs.setSystemPack(pack);
            ui.post(() -> setBusy(true, getString(R.string.transcribing)));
            markInflight("transcribe " + audio.getName());
            try {
                Transcriber.Result r = Transcriber.transcribe(h.models(), audio, langs);
                String shown = r.detectedLang != null ? r.detectedLang : wanted;
                ui.post(() -> onResult(r.text, getString(R.string.meta_file,
                        shown, r.decodeMs, r.runMs)));
            } finally {
                clearInflight();
            }
        }, error -> ui.post(() -> {
            if (error != null) {
                ModelStore.log(this, "transcribe failed: " + error);
                fail(error);
            } else {
                setBusy(false, null);
            }
        }));
    }

    private void onResult(String text, String meta) {
        boolean empty = text == null || text.trim().isEmpty();
        outView.setText(empty ? getString(R.string.empty_state) : text);
        partialView.setText("");
        metaView.setText(meta);
        statusView.setText(empty ? R.string.status_nothing : R.string.status_done);
        prefs.setLastResult(outView.getText().toString(), meta);
        prefs.clearCrashState();
        setBusy(false, null);
    }

    // --- share / view intake -------------------------------------------------

    private void handleShareIntent(Intent intent) {
        if (intent == null) {
            return;
        }
        String action = intent.getAction();
        if (!Intent.ACTION_SEND.equals(action) && !Intent.ACTION_VIEW.equals(action)) {
            return;
        }
        Uri uri = intent.getParcelableExtra(Intent.EXTRA_STREAM);
        if (uri == null) {
            uri = intent.getData();
        }
        if (uri == null) {
            return;
        }
        if (live || progress.getVisibility() == View.VISIBLE || recorder.isRecording()) {
            Toast.makeText(this, R.string.finish_current, Toast.LENGTH_LONG).show();
            return;
        }
        final Uri target = uri;
        setBusy(true, getString(R.string.copying_audio));
        io.execute(() -> {
            File local = null;
            try {
                local = copyToCache(target, "shared.dat");
                final File audio = local;
                ui.post(() -> transcribe(audio));
            } catch (Throwable t) {
                Log.e(TAG, "shared audio failed", t);
                ui.post(() -> fail(messageOf(t)));
            }
        });
    }

    // --- results -------------------------------------------------------------

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (resultCode != RESULT_OK || data == null) {
            return;
        }

        if (requestCode == REQ_PICK && data.getData() != null) {
            final Uri uri = data.getData();
            setBusy(true, getString(R.string.copying_audio));
            io.execute(() -> {
                try {
                    File local = copyToCache(uri, "input.dat");
                    ui.post(() -> transcribe(local));
                } catch (Throwable t) {
                    Log.e(TAG, "audio import failed", t);
                    ui.post(() -> fail(messageOf(t)));
                }
            });
            return;
        }

        if (requestCode == REQ_IMPORT) {
            final List<Uri> uris = new ArrayList<>();
            ClipData clip = data.getClipData();
            if (clip != null) {
                for (int i = 0; i < clip.getItemCount(); i++) {
                    uris.add(clip.getItemAt(i).getUri());
                }
            } else if (data.getData() != null) {
                uris.add(data.getData());
            }
            if (uris.isEmpty()) {
                return;
            }
            setBusy(true, getString(R.string.importing, uris.size()));
            io.execute(() -> {
                int ok = 0;
                String error = null;
                for (Uri uri : uris) {
                    try {
                        File f = ModelStore.importUri(this, uri);
                        ModelStore.log(this, "imported " + f.getName() + " " + f.length());
                        ok++;
                    } catch (Throwable t) {
                        Log.e(TAG, "import failed: " + uri, t);
                        error = messageOf(t);
                    }
                }
                final int imported = ok;
                final String err = error;
                ui.post(() -> {
                    setBusy(false, getString(R.string.imported, imported)
                            + (err != null ? " · " + err : ""));
                    refreshModels();
                });
            });
            return;
        }

        if (requestCode == REQ_SAVE && data.getData() != null) {
            final Uri uri = data.getData();
            final String text = outView.getText().toString();
            io.execute(() -> {
                try (OutputStream os = getContentResolver().openOutputStream(uri)) {
                    if (os == null) {
                        throw new IOException("cannot write " + uri);
                    }
                    os.write(text.getBytes(StandardCharsets.UTF_8));
                    ui.post(() -> toast(R.string.saved));
                } catch (Throwable t) {
                    Log.e(TAG, "save failed", t);
                    ui.post(() -> fail(messageOf(t)));
                }
            });
        }
    }

    private void saveText() {
        if (hasNoResult()) {
            toast(R.string.nothing_to_save);
            return;
        }
        Intent intent = new Intent(Intent.ACTION_CREATE_DOCUMENT);
        intent.addCategory(Intent.CATEGORY_OPENABLE);
        intent.setType("text/plain");
        intent.putExtra(Intent.EXTRA_TITLE, "transcript.txt");
        startActivityForResult(intent, REQ_SAVE);
    }

    /** Writes the transcript to shared storage and hands it to any app. */
    private void shareText() {
        if (hasNoResult()) {
            toast(R.string.nothing_to_share);
            return;
        }
        final String text = outView.getText().toString();
        io.execute(() -> {
            try {
                File f = ShareFiles.newTranscript(this, text);
                final Uri uri = ShareFiles.shareUri(this, f);
                ui.post(() -> {
                    Intent send = new Intent(Intent.ACTION_SEND);
                    send.setType("text/plain");
                    send.putExtra(Intent.EXTRA_TEXT, text);
                    if (uri != null) {
                        send.putExtra(Intent.EXTRA_STREAM, uri);
                        send.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
                    }
                    startActivity(Intent.createChooser(send, getString(R.string.share_transcript)));
                });
            } catch (Throwable t) {
                Log.e(TAG, "share failed", t);
                ui.post(() -> fail(messageOf(t)));
            }
        });
    }

    /** Clear this activity's transcript without cancelling live dictation.
     * Pending recognition callbacks from the old session are rejected by the
     * generation counter in LiveRecognition. */
    private void clearResult() {
        if (liveRecognition != null) liveRecognition.clearTranscript();
        outView.setText(live ? "" : getString(R.string.empty_state));
        partialView.setText("");
        metaView.setText("");
        prefs.setLastResult("", "");
        if (!live) statusView.setText(R.string.result_cleared);
        copyView.setEnabled(false);
        saveView.setEnabled(false);
        shareView.setEnabled(false);
        clearResultView.setEnabled(live && !liveStopping);
    }

    private void copyResult() {
        CharSequence text = outView.getText();
        if (hasNoResult()) {
            return;
        }
        ClipboardManager cm = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
        cm.setPrimaryClip(ClipData.newPlainText("transcript", text));
        toast(R.string.copied);
    }

    private void copyLog() {
        ClipboardManager cm = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
        String log = ModelStore.readLog(this);
        cm.setPrimaryClip(ClipData.newPlainText("tinyasr log", log.isEmpty() ? "(empty)" : log));
        toast(R.string.log_copied);
    }

    /** Enable the auxiliary voice keyboard; no assistant role is needed. */
    private void openVoiceImeSettings() {
        if (!hasMic(this)) {
            requestPermissions(new String[]{android.Manifest.permission.RECORD_AUDIO}, REQ_MIC_IME);
            return;
        }
        try {
            startActivity(new Intent(Settings.ACTION_INPUT_METHOD_SETTINGS));
            toast(R.string.voice_setup_hint);
        } catch (ActivityNotFoundException e) {
            fail(getString(R.string.voice_setup_hint));
        }
    }

    /** Opens the system speech-recognition picker, where this app can be chosen. */
    private void openSttSettings() {
        Intent intent = new Intent(Settings.ACTION_VOICE_INPUT_SETTINGS);
        try {
            startActivity(intent);
            toast(R.string.stt_hint);
        } catch (ActivityNotFoundException e) {
            try {
                startActivity(new Intent(Settings.ACTION_SETTINGS));
                toast(R.string.stt_hint);
            } catch (Throwable t2) {
                fail(getString(R.string.stt_manual));
            }
        }
    }

    // --- explicitly requested release updates -------------------------------

    /** Dedicated modal: update messages must never appear in the transcription
     * status TextView, even when a network error occurs. */
    private void showUpdateDialog() {
        if (updateDialog != null && updateDialog.isShowing()) return;
        LinearLayout content = new LinearLayout(this);
        content.setOrientation(LinearLayout.VERTICAL);
        int pad = (int) (24 * getResources().getDisplayMetrics().density);
        content.setPadding(pad, pad / 2, pad, pad / 2);
        updateDialogMessage = new TextView(this);
        updateDialogMessage.setTextSize(16);
        content.addView(updateDialogMessage);
        updateDialogProgress = new ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal);
        LinearLayout.LayoutParams barLayout = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, pad / 2);
        barLayout.topMargin = pad / 2;
        content.addView(updateDialogProgress, barLayout);
        updateDialog = new AlertDialog.Builder(this)
                .setTitle(R.string.update_title)
                .setView(content)
                .setNegativeButton(R.string.update_close, (dialog, button) -> {})
                .setPositiveButton(R.string.update_retry, (dialog, button) -> {})
                .setNeutralButton(R.string.update_app_settings,
                        (dialog, button) -> openAppNetworkSettings())
                .create();
        updateDialog.setOnDismissListener(dialog -> {
            updateCancelled.set(true);
            updateDialog = null;
            updateDialogMessage = null;
            updateDialogProgress = null;
        });
        updateDialog.show();
        updateDialog.getButton(AlertDialog.BUTTON_NEUTRAL).setVisibility(View.GONE);
    }

    private void updateDialogState(String message, boolean running, int actionLabel,
                                   Runnable onAction) {
        if (updateDialog == null || !updateDialog.isShowing()) return;
        updateDialogMessage.setText(message);
        updateDialogProgress.setVisibility(running ? View.VISIBLE : View.GONE);
        if (running) updateDialogProgress.setIndeterminate(true);
        Button action = updateDialog.getButton(AlertDialog.BUTTON_POSITIVE);
        action.setText(actionLabel);
        action.setEnabled(!running && onAction != null);
        action.setOnClickListener(v -> { if (onAction != null) onAction.run(); });
        updateDialog.getButton(AlertDialog.BUTTON_NEUTRAL).setVisibility(View.GONE);
    }

    private boolean updateDialogVisible() {
        return updateDialog != null && updateDialog.isShowing()
                && !isFinishing() && !isDestroyed();
    }

    private void completeUpdateOperation() {
        updateBusy = false;
        updateView.setEnabled(true);
    }

    /** No network call occurs unless the user taps Check for updates. */
    private void checkForUpdates() {
        if (updateBusy || live || recorder.isRecording()
                || progress.getVisibility() == View.VISIBLE) {
            toast(R.string.finish_current);
            return;
        }
        showUpdateDialog();
        if (downloadedUpdate != null && downloadedUpdate.isFile()) {
            updateDialogState(getString(R.string.update_ready), false,
                    R.string.update_install, this::installDownloadedUpdate);
        } else {
            runUpdateCheck();
        }
    }

    private void runUpdateCheck() {
        if (updateBusy || !updateDialogVisible()) return;
        updateCancelled.set(false);
        updateBusy = true;
        updateView.setEnabled(false);
        updateDialogState(getString(R.string.update_checking), true,
                R.string.update_retry, null);
        io.execute(() -> {
            try {
                ReleaseUpdater.Release release = ReleaseUpdater.findLatest(getPackageName());
                ui.post(() -> {
                    completeUpdateOperation();
                    if (!updateDialogVisible()) return;
                    if (release.tag.equals(getString(R.string.built_release_tag))) {
                        updateDialogState(getString(R.string.update_current), false,
                                R.string.update_close, () -> updateDialog.dismiss());
                    } else {
                        updateDialogState(getString(R.string.update_prompt, release.tag), false,
                                R.string.update_download, () -> downloadUpdate(release));
                    }
                });
            } catch (Exception e) {
                Log.w(TAG, "release check failed", e);
                ui.post(() -> {
                    completeUpdateOperation();
                    if (!updateDialogVisible()) return;
                    updateDialogState(updateErrorMessage(e), false,
                            R.string.update_retry, this::runUpdateCheck);
                    if (isUpdateNetworkError(e)) {
                        updateDialog.getButton(AlertDialog.BUTTON_NEUTRAL)
                                .setVisibility(View.VISIBLE);
                    }
                });
            }
        });
    }

    /** A DNS failure gets actionable copy, not a raw exception in Live status. */
    private boolean isUpdateNetworkError(Throwable error) {
        Throwable cursor = error;
        while (cursor != null) {
            if (cursor instanceof UnknownHostException) return true;
            cursor = cursor.getCause();
        }
        return false;
    }

    private String updateErrorMessage(Exception error) {
        if (isUpdateNetworkError(error)) return getString(R.string.update_network_unavailable);
        return getString(R.string.update_failed, messageOf(error));
    }

    /** INTERNET is a normal Android permission. OEM mobile-data switches
     * cannot be granted by this app: send the user to its system app settings. */
    private void openAppNetworkSettings() {
        try {
            Intent intent = new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                    Uri.parse("package:" + getPackageName()));
            startActivity(intent);
        } catch (ActivityNotFoundException e) {
            Toast.makeText(this, R.string.update_network_unavailable, Toast.LENGTH_LONG).show();
        }
    }

    private void downloadUpdate(ReleaseUpdater.Release release) {
        if (updateBusy || !updateDialogVisible()) return;
        updateCancelled.set(false);
        updateBusy = true;
        updateView.setEnabled(false);
        updateDialogState(getString(R.string.update_downloading), true,
                R.string.update_download, null);
        updateDialogProgress.setIndeterminate(release.size <= 0);
        updateDialogProgress.setMax(100);
        updateDialogProgress.setProgress(0);
        io.execute(() -> {
            try {
                File apk = ReleaseUpdater.download(this, release, (bytes, total) -> {
                    ui.post(() -> {
                        if (!updateDialogVisible() || total <= 0) return;
                        updateDialogProgress.setIndeterminate(false);
                        updateDialogProgress.setProgress((int) Math.min(100, bytes * 100 / total));
                    });
                }, updateCancelled);
                ui.post(() -> {
                    completeUpdateOperation();
                    downloadedUpdate = apk;
                    if (!updateDialogVisible()) return;
                    updateDialogState(getString(R.string.update_verified, release.tag), false,
                            R.string.update_install, this::installDownloadedUpdate);
                });
            } catch (Exception e) {
                Log.w(TAG, "APK update failed", e);
                ui.post(() -> {
                    completeUpdateOperation();
                    if (!updateDialogVisible()) return;
                    updateDialogState(updateErrorMessage(e), false,
                            R.string.update_retry, () -> downloadUpdate(release));
                });
            }
        });
    }

    private void installDownloadedUpdate() {
        if (downloadedUpdate == null || !downloadedUpdate.isFile() || !updateDialogVisible()) return;
        try {
            // Validate again because another process or a stale cache can
            // change APK contents between download and user confirmation.
            ReleaseUpdater.verifyApk(this, downloadedUpdate);
            if (!ReleaseUpdater.requestInstallAccess(this)) {
                updateDialogState(getString(R.string.update_allow_install), false,
                        R.string.update_install, this::installDownloadedUpdate);
                return;
            }
            ReleaseUpdater.launchInstaller(this, downloadedUpdate);
        } catch (Exception e) {
            Log.w(TAG, "APK install handoff failed", e);
            updateDialogState(updateErrorMessage(e), false,
                    R.string.update_install, this::installDownloadedUpdate);
        }
    }

    // --- helpers -------------------------------------------------------------

    /**
     * A missing view id is a build-time mistake, but the symptom is a shrug of
     * a NullPointerException on the first tap. Name it here instead, right at
     * startup, and put it in the log so "Copy log" can show it.
     */
    private void requireViews() {
        List<String> missing = new ArrayList<>();
        check(missing, packView, "pack");
        check(missing, pickView, "pick");
        check(missing, recView, "rec");
        check(missing, liveView, "live");
        check(missing, importView, "importBtn");
        check(missing, saveView, "saveBtn");
        check(missing, shareView, "shareBtn");
        check(missing, copyView, "copy");
        check(missing, clearResultView, "clearResultBtn");
        check(missing, sttView, "sttBtn");
        check(missing, languageView, "languageBtn");
        check(missing, voiceImeView, "voiceImeBtn");
        check(missing, removeView, "removeBtn");
        check(missing, logView, "logBtn");
        check(missing, enableView, "enableBtn");
        check(missing, updateView, "updateBtn");
        check(missing, progress, "prog");
        check(missing, statusView, "status");
        check(missing, outView, "out");
        check(missing, partialView, "partial");
        check(missing, metaView, "meta");
        check(missing, hintView, "hint");
        if (!missing.isEmpty()) {
            String what = "layout is missing views: " + TextUtils.join(", ", missing);
            ModelStore.log(this, what);
            throw new IllegalStateException(what);
        }
    }

    private static void check(List<String> missing, View view, String id) {
        if (view == null) {
            missing.add(id);
        }
    }

    private boolean hasNoResult() {
        String s = outView.getText().toString().trim();
        return s.isEmpty() || s.equals(getString(R.string.empty_state));
    }

    private File copyToCache(Uri uri, String name) throws IOException {
        File local = new File(getCacheDir(), name);
        try (InputStream in = getContentResolver().openInputStream(uri);
             OutputStream os = new FileOutputStream(local)) {
            if (in == null) {
                throw new IOException("cannot open " + uri);
            }
            byte[] buf = new byte[1 << 16];
            int n;
            while ((n = in.read(buf)) > 0) {
                os.write(buf, 0, n);
            }
        }
        return local;
    }

    private static String messageOf(Throwable t) {
        String m = t.getMessage();
        return m == null || m.isEmpty() ? t.getClass().getSimpleName() : m;
    }

    private static boolean hasMic(Context context) {
        return context.checkSelfPermission(android.Manifest.permission.RECORD_AUDIO)
                == android.content.pm.PackageManager.PERMISSION_GRANTED;
    }

    private void setBusy(boolean isBusy, String status) {
        progress.setVisibility(isBusy ? View.VISIBLE : View.GONE);
        importView.setEnabled(!isBusy);
        boolean enabled = !isBusy && !hasNoResult();
        saveView.setEnabled(enabled);
        shareView.setEnabled(enabled);
        copyView.setEnabled(enabled);
        clearResultView.setEnabled((!isBusy && !hasNoResult()) || (live && !liveStopping));
        removeView.setEnabled(!isBusy);
        logView.setEnabled(!isBusy);
        sttView.setEnabled(!isBusy);
        voiceImeView.setEnabled(!isBusy);
        packView.setEnabled(!isBusy);
        languageView.setEnabled(!isBusy && !packFiles.isEmpty() && !prefs.safeMode());
        updateView.setEnabled(!isBusy && !updateBusy);
        if (status != null) {
            statusView.setText(status);
        }
        updateButtons();
    }

    private void updateButtons() {
        boolean canStart = !prefs.safeMode() && !packFiles.isEmpty()
                && ModelStore.hasVad(this) && !recorder.isRecording() && !live
                && progress.getVisibility() != View.VISIBLE;
        languageView.setEnabled(canStart);
        pickView.setEnabled(canStart && progress.getVisibility() != View.VISIBLE);
        recView.setEnabled(canStart || recorder.isRecording());
        recView.setText(recorder.isRecording() ? R.string.stop_recording : R.string.record);
        liveView.setEnabled((live && !liveStopping) || canStart);
        liveView.setText(live ? R.string.stop_live : R.string.live);
        enableView.setVisibility(prefs.safeMode() ? View.VISIBLE : View.GONE);
    }

    private void fail(String message) {
        setBusy(false, getString(R.string.error_prefix, message == null ? "" : message));
        Toast.makeText(this, message, Toast.LENGTH_LONG).show();
    }

    private void toast(int res) {
        Toast.makeText(this, res, Toast.LENGTH_SHORT).show();
    }

    private void markInflight(String what) {
        prefs.markInflight(what);
    }

    private void clearInflight() {
        prefs.clearInflight();
    }

    @Override
    protected void onDestroy() {
        updateCancelled.set(true);
        if (updateDialog != null) updateDialog.dismiss();
        super.onDestroy();
        if (recorder.isRecording()) {
            recorder.stop();
        }
        if (liveRecognition != null) liveRecognition.cancel();
        Engine.get().unload(null);
        io.shutdownNow();
    }

    /** AdapterView.OnItemSelectedListener with the boilerplate removed. */
    private abstract static class SimpleItemSelected implements android.widget.AdapterView.OnItemSelectedListener {
        @Override
        public void onNothingSelected(android.widget.AdapterView<?> parent) {
        }

        @Override
        public void onItemSelected(android.widget.AdapterView<?> parent, View view, int position, long id) {
            onItemSelected(position);
        }

        public abstract void onItemSelected(int position);
    }
}
