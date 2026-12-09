package dev.tinyasr.app;

import android.content.Context;
import android.content.SharedPreferences;

import java.io.File;

/**
 * Typed access to everything the app persists. Keeping the keys in one place
 * avoids the stringly-typed SharedPreferences calls scattered through the UI,
 * and makes the crash marker's commit()/remove() pairing obvious.
 */
public final class Prefs {

    private static final String NAME = "tinyasr";

    private static final String KEY_LAST_TEXT = "last_text";
    private static final String KEY_LAST_META = "last_meta";
    private static final String KEY_INFLIGHT = "inflight";
    private static final String KEY_LAST_CRASH = "last_crash";
    private static final String KEY_CRASHES = "crashes";
    private static final String KEY_SAFE_MODE = "safe_mode";
    private static final String KEY_LANG_PREFIX = "lang:";
    private static final String KEY_ALLOWED_PREFIX = "allowed:"; // legacy migration
    private static final String KEY_SELECTION_PREFIX = "selection:";
    private static final String KEY_MANUAL_PREFIX = "manual_selection:";
    private static final String KEY_SYSTEM_PACK = "system_pack";
    private static final String KEY_AVAILABLE_PREFIX = "languages:";
    private static final String KEY_SHOW_METER = "voice_meter";

    private final SharedPreferences prefs;

    public Prefs(Context context) {
        this.prefs = context.getApplicationContext()
                .getSharedPreferences(NAME, Context.MODE_PRIVATE);
    }

    // --- last result ---------------------------------------------------------

    public String lastText() {
        return prefs.getString(KEY_LAST_TEXT, "");
    }

    public String lastMeta() {
        return prefs.getString(KEY_LAST_META, "");
    }

    public void setLastResult(String text, String meta) {
        prefs.edit().putString(KEY_LAST_TEXT, text).putString(KEY_LAST_META, meta).apply();
    }

    // --- crash marker --------------------------------------------------------

    /** Written with commit() right before a native call; removed right after. */
    public void markInflight(String what) {
        prefs.edit().putString(KEY_INFLIGHT, what).commit();
    }

    public void clearInflight() {
        prefs.edit().remove(KEY_INFLIGHT).commit();
    }

    /**
     * The marker left by the previous process, if it died inside a native call.
     * Clears it in the same commit so it is reported once.
     */
    public String takeInflight() {
        String v = prefs.getString(KEY_INFLIGHT, null);
        if (v != null) {
            prefs.edit().remove(KEY_INFLIGHT).commit();
        }
        return v;
    }

    public int bumpCrash(String inflight) {
        int crashes = prefs.getInt(KEY_CRASHES, 0) + 1;
        prefs.edit()
                .putInt(KEY_CRASHES, crashes)
                .putString(KEY_LAST_CRASH, inflight)
                .commit();
        return crashes;
    }

    public String lastCrash() {
        return prefs.getString(KEY_LAST_CRASH, null);
    }

    public void clearCrashState() {
        prefs.edit().putInt(KEY_CRASHES, 0).putBoolean(KEY_SAFE_MODE, false)
                .remove(KEY_LAST_CRASH).apply();
    }

    public boolean safeMode() {
        return prefs.getBoolean(KEY_SAFE_MODE, false);
    }

    public void setSafeMode(boolean on) {
        prefs.edit().putBoolean(KEY_SAFE_MODE, on).apply();
    }

    // --- per pack ------------------------------------------------------------

    public String languageSelectionFor(File pack) {
        String name = pack.getName();
        String selected = prefs.getString(KEY_SELECTION_PREFIX + name, null);
        return selected != null ? selected : LanguagePolicy.migrate(
                prefs.getString(KEY_LANG_PREFIX + name, null),
                prefs.getString(KEY_ALLOWED_PREFIX + name, null));
    }

    public void setLanguageSelection(File pack, String selection) {
        String name = pack.getName();
        String normalized = LanguagePolicy.normalizeSelection(selection);
        SharedPreferences.Editor change = prefs.edit()
                .putString(KEY_SELECTION_PREFIX + name, normalized)
                .remove(KEY_LANG_PREFIX + name)
                .remove(KEY_ALLOWED_PREFIX + name);
        if (!LanguagePolicy.AUTO.equals(normalized)) {
            change.putString(KEY_MANUAL_PREFIX + name, normalized);
        }
        change.apply();
    }

    /** Remembers the last manual choice while Auto remains authoritative. */
    public String lastManualSelection(File pack) {
        if (pack == null) return null;
        return prefs.getString(KEY_MANUAL_PREFIX + pack.getName(), null);
    }

    public boolean voiceMeterEnabled() { return prefs.getBoolean(KEY_SHOW_METER, true); }

    public void setVoiceMeterEnabled(boolean enabled) {
        prefs.edit().putBoolean(KEY_SHOW_METER, enabled).apply();
    }

    /** Exact language metadata from the loaded model, never guessed from filename. */
    public void cacheAvailableLanguages(File pack, String[] codes) {
        if (pack != null && codes != null && codes.length > 0) {
            prefs.edit().putString(KEY_AVAILABLE_PREFIX + pack.getName(),
                    LanguagePolicy.csv(LanguagePolicy.allowed(codes, null))).apply();
        }
    }

    public java.util.List<String> availableLanguages(File pack) {
        if (pack == null) return new java.util.ArrayList<>();
        return LanguagePolicy.codes(prefs.getString(KEY_AVAILABLE_PREFIX + pack.getName(), ""));
    }

    public void setSystemPack(File pack) {
        prefs.edit().putString(KEY_SYSTEM_PACK, pack.getName()).apply();
    }

    public File systemPack(java.util.List<File> installed) {
        String name = prefs.getString(KEY_SYSTEM_PACK, null);
        if (name == null) return installed.isEmpty() ? null : installed.get(0);
        for (File pack : installed) {
            if (name.equals(pack.getName())) return pack;
        }
        return null;
    }

}
