package dev.tinyasr.app;

import android.Manifest;
import android.app.Activity;
import android.content.pm.PackageManager;
import android.view.WindowManager;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.res.Configuration;
import android.graphics.Insets;
import android.os.Build;
import android.os.Bundle;
import android.view.Gravity;
import android.view.View;
import android.view.WindowInsets;
import android.widget.FrameLayout;
import android.widget.TextView;
import java.io.IOException;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.function.Consumer;
import org.json.JSONException;
import org.json.JSONObject;

/** Opt-in Rust/egui preview Activity. Existing MainActivity and IME remain unchanged. */
public final class RustSpeechActivity extends Activity {
    private FrameLayout root;
    private IrisLiveSTTEguiSurface surface;
    private volatile boolean sessionOpen;
    private volatile boolean stopped = true;
    private volatile boolean terminated;
    private boolean initializing;
    private RustSpeechAudio microphone;
    private final ExecutorService initialization = Executors.newSingleThreadExecutor(
            task -> new Thread(task, "koba-rust-model-provisioning"));
    private boolean permissionPending;
    private static final int RECORD_AUDIO_REQUEST = 201;

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        microphone = new RustSpeechAudio(this);
        RustSpeechBridge.setUpdateCallback(() -> {
            IrisLiveSTTEguiNative.requestAnyRender();
            runOnUiThread(this::reconcileMicrophone);
        });
        root = new FrameLayout(this);
        root.setBackgroundColor(0xff191f2a);
        configureInsets(root);
        setContentView(root);
    }

    private void configureInsets(View target) {
        if (Build.VERSION.SDK_INT < 30) {
            target.setFitsSystemWindows(true);
            return;
        }
        getWindow().setDecorFitsSystemWindows(false);
        target.setOnApplyWindowInsetsListener((view, insets) -> {
            Insets safe = insets.getInsets(WindowInsets.Type.systemBars()
                    | WindowInsets.Type.displayCutout() | WindowInsets.Type.ime());
            view.setPadding(safe.left, safe.top, safe.right, safe.bottom);
            return WindowInsets.CONSUMED;
        });
    }

    @Override protected void onStart() {
        super.onStart();
        stopped = false;
        if (sessionOpen) {
            attachRenderer();
        } else if (!initializing) {
            initializeOffline();
        }
    }

    /** The full flavor can ship large .tzf packs. Never decompress assets on
     * Android's main/UI thread, and never write model copies into another dir. */
    private void initializeOffline() {
        initializing = true;
        showFailure("Preparing Iris Live STT offline models…");
        initialization.execute(() -> {
            boolean opened = false;
            String failure = null;
            try {
                ModelStore.installBundled(this);
                if (!terminated) {
                    opened = RustSpeechBridge.open(getFilesDir().getAbsolutePath());
                    if (!opened) failure = "Cannot initialize the Rust speech client";
                }
            } catch (IOException error) {
                failure = "Cannot prepare offline speech models";
            } catch (UnsatisfiedLinkError error) {
                failure = "Rust speech library is not packaged with this build";
            } catch (RuntimeException error) {
                failure = "Rust speech initialization failed";
            }
            final boolean ready = opened;
            final String message = failure;
            runOnUiThread(() -> finishInitialization(ready, message));
        });
    }

    private void finishInitialization(boolean opened, String failure) {
        initializing = false;
        if (terminated) {
            if (opened) RustSpeechBridge.close();
            return;
        }
        sessionOpen = opened;
        if (!opened) {
            showFailure(failure == null ? "Cannot initialize the Rust speech client" : failure);
            return;
        }
        if (!stopped) attachRenderer();
    }

    private void attachRenderer() {
        if (stopped || !sessionOpen) return;
        if (surface == null) {
            long handle = IrisLiveSTTEguiNative.create();
            if (handle == 0) {
                showFailure("Cannot create the Rust egui renderer");
                return;
            }
            surface = new IrisLiveSTTEguiSurface(this, handle);
            IrisLiveSTTEguiNative.attach(surface);
            root.removeAllViews();
            root.addView(surface, new FrameLayout.LayoutParams(-1, -1));
        }
        surface.resumeDrawing();
        reconcileMicrophone();
    }

    /** Adapter reads state from the Rust application; it never duplicates ASR policy. */
    private void reconcileMicrophone() {
        if (!sessionOpen || isFinishing() || isDestroyed()) return;
        try {
            JSONObject snapshot = new JSONObject(RustSpeechBridge.snapshot());
            boolean recording = "recording".equals(snapshot.optString("phase"));
            long generation = snapshot.optLong("generation", 0);
            if (recording && checkSelfPermission(Manifest.permission.RECORD_AUDIO)
                    != PackageManager.PERMISSION_GRANTED) {
                microphone.setCapturing(false, generation);
                if (!permissionPending) {
                    permissionPending = true;
                    requestPermissions(new String[]{Manifest.permission.RECORD_AUDIO},
                            RECORD_AUDIO_REQUEST);
                }
                return;
            }
            microphone.setCapturing(recording, generation);
            if (recording) getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            else getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        } catch (JSONException | IllegalStateException failure) {
            microphone.setCapturing(false, 0);
            RustSpeechBridge.command(11, "Cannot read Rust speech state");
        }
    }

    @Override public void onRequestPermissionsResult(
            int requestCode, String[] permissions, int[] grants) {
        super.onRequestPermissionsResult(requestCode, permissions, grants);
        if (requestCode != RECORD_AUDIO_REQUEST) return;
        permissionPending = false;
        if (grants.length == 0 || grants[0] != PackageManager.PERMISSION_GRANTED) {
            RustSpeechBridge.command(11, "Microphone permission denied");
        } else {
            reconcileMicrophone();
        }
    }

    @Override protected void onStop() {
        stopped = true;
        if (surface != null) surface.pauseDrawing();
        microphone.setCapturing(false, 0);
        getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        // A visible standalone preview must not leave the microphone running
        // in the background. The native core mediates the actual transition.
        try { if (sessionOpen) RustSpeechBridge.command(10, ""); }
        catch (RuntimeException ignored) { /* Session already stopped. */ }
        super.onStop();
    }

    @Override protected void onDestroy() {
        terminated = true;
        initialization.shutdown();
        RustSpeechBridge.setUpdateCallback(null);
        microphone.close();
        if (surface != null) {
            surface.dispose();
            surface = null;
        }
        if (sessionOpen) {
            RustSpeechBridge.close();
            sessionOpen = false;
        }
        super.onDestroy();
    }

    @Override public void onConfigurationChanged(Configuration configuration) {
        super.onConfigurationChanged(configuration);
        root.requestApplyInsets();
        if (surface != null) surface.scheduleRender(0);
    }

    void showFailure(String message) {
        TextView label = new TextView(this);
        label.setGravity(Gravity.CENTER);
        label.setTextColor(0xffffffff);
        label.setText(message);
        root.removeAllViews();
        root.addView(label, new FrameLayout.LayoutParams(-1, -1));
    }

    void copyToClipboard(String text) {
        ClipboardManager clipboard = getSystemService(ClipboardManager.class);
        if (clipboard != null) clipboard.setPrimaryClip(ClipData.newPlainText("Iris Live STT", text));
    }

    void readClipboard(Consumer<String> callback) {
        ClipboardManager clipboard = getSystemService(ClipboardManager.class);
        ClipData data = clipboard == null ? null : clipboard.getPrimaryClip();
        CharSequence value = data == null || data.getItemCount() == 0
                ? null : data.getItemAt(0).getText();
        callback.accept(value != null && value.length() <= 65536 ? value.toString() : "");
    }
}
