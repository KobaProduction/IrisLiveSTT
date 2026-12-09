package dev.tinyasr.app;

import android.content.Context;
import android.content.ContextParams;
import android.os.Build;
import android.content.Intent;
import android.os.Bundle;
import android.speech.RecognitionService;
import android.speech.RecognizerIntent;
import android.speech.SpeechRecognizer;
import android.util.Log;
import java.io.File;
import java.util.ArrayList;

/** Standard Android speech API. Shares the same engine owner and language policy
 * as the activity and the auxiliary input method. */
public class TinyAsrRecognitionService extends RecognitionService {
    private LiveRecognition active;

    @Override protected void onStartListening(Intent intent, Callback callback) {
        if (active != null) {
            try { callback.error(SpeechRecognizer.ERROR_RECOGNIZER_BUSY); }
            catch (Exception e) { Log.w("tinyasr", "callback failed", e); }
            return;
        }
        Prefs prefs = new Prefs(this);
        File pack = prefs.systemPack(ModelStore.packs(this));
        // The configured mode is authoritative for every entry point.
        // A caller's language extra must not silently narrow Auto or re-enable a language.
        final String wanted;
        try {
            wanted = pack == null ? LanguagePolicy.AUTO : prefs.languageSelectionFor(pack);
        } catch (IllegalArgumentException e) {
            try { callback.error(SpeechRecognizer.ERROR_CLIENT); }
            catch (Exception failure) { Log.w("tinyasr", "callback failed", failure); }
            return;
        }
        boolean partials = intent != null && intent.getBooleanExtra(RecognizerIntent.EXTRA_PARTIAL_RESULTS, false);
        final LiveRecognition[] holder = new LiveRecognition[1];
        // Preserve the requesting application's attribution for RECORD_AUDIO on API 31+.
        Context audioContext = this;
        if (Build.VERSION.SDK_INT >= 31) {
            audioContext = createContext(new ContextParams.Builder()
                    .setNextAttributionSource(callback.getCallingAttributionSource()).build());
        }
        holder[0] = new LiveRecognition(audioContext, pack, wanted, 60_000, 4_000,
                new LiveRecognition.Listener() {
                    @Override public void ready(String langs) {
                        if (active != holder[0]) return;
                        try {
                            callback.readyForSpeech(new Bundle());
                            callback.beginningOfSpeech();
                        } catch (Exception e) { holder[0].cancel(); }
                    }
                    @Override public void text(String committed, String partial) {
                        if (active != holder[0] || !partials) return;
                        try {
                            String text = (committed + " " + partial).trim();
                            if (!text.isEmpty()) callback.partialResults(result(text));
                        } catch (Exception e) { holder[0].cancel(); }
                    }
                    @Override public void done(String text, String error, String diagnostic) {
                        if (active != holder[0]) return;
                        active = null;
                        try {
                            if (error != null) callback.error(SpeechRecognizer.ERROR_CLIENT);
                            else if (text.isEmpty()) callback.error(SpeechRecognizer.ERROR_NO_MATCH);
                            else {
                                callback.endOfSpeech();
                                callback.results(result(text));
                            }
                        } catch (Exception e) { Log.w("tinyasr", "callback failed", e); }
                    }
                });
        active = holder[0];
        active.start();
    }

    @Override protected void onStopListening(Callback callback) {
        if (active != null) active.stop();
    }

    @Override protected void onCancel(Callback callback) {
        if (active != null) active.cancel();
        active = null;
    }

    @Override public void onDestroy() {
        if (active != null) active.cancel();
        active = null;
        super.onDestroy();
    }

    private static Bundle result(String text) {
        Bundle bundle = new Bundle();
        ArrayList<String> list = new ArrayList<>();
        list.add(text);
        bundle.putStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION, list);
        return bundle;
    }

    public static String describe(Context context) {
        File pack = new Prefs(context).systemPack(ModelStore.packs(context));
        return pack == null ? "no pack selected" : pack.getName();
    }
}
