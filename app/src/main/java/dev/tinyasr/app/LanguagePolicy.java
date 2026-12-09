package dev.tinyasr.app;

import java.util.ArrayList;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Locale;
import java.util.Set;

/** Never send an empty or unsupported language list to the native engine:
 * the native API interprets it as all model languages. */
final class LanguagePolicy {
    static final String AUTO = "auto";

    private LanguagePolicy() {}

    static List<String> codes(String csv) {
        Set<String> result = new LinkedHashSet<>();
        if (csv != null) {
            for (String code : csv.split(",")) {
                String normalized = code.trim().toLowerCase(Locale.ROOT);
                if (!normalized.isEmpty()) result.add(normalized);
            }
        }
        return new ArrayList<>(result);
    }

    static String csv(List<String> codes) {
        StringBuilder out = new StringBuilder();
        for (String code : codes) {
            if (out.length() > 0) out.append(',');
            out.append(code);
        }
        return out.toString();
    }

    static List<String> allowed(String[] supported, String whitelist) {
        List<String> available = new ArrayList<>();
        if (supported != null) {
            for (String code : supported) {
                if (code != null && !code.isEmpty()) {
                    String normalized = code.trim().toLowerCase(Locale.ROOT);
                    if (!normalized.isEmpty() && !available.contains(normalized)) {
                        available.add(normalized);
                    }
                }
            }
        }
        if (whitelist != null) {
            available.retainAll(codes(whitelist));
        }
        if (available.isEmpty()) {
            throw new IllegalArgumentException("No enabled languages in this model; select languages again");
        }
        return available;
    }

    /** One stored choice: auto, or a nonempty comma-separated set of model codes. */
    static String normalizeSelection(String selection) {
        List<String> selected = codes(selection);
        if (selected.isEmpty() || (selected.contains(AUTO) && selected.size() != 1)) {
            throw new IllegalArgumentException("Select Auto or at least one language");
        }
        return csv(selected);
    }

    /** Preserve old explicit restrictions when migrating the two-control UI. */
    static String migrate(String oldChoice, String oldAllowed) {
        List<String> fixed = codes(oldChoice);
        List<String> allowed = codes(oldAllowed);
        if (oldAllowed != null && allowed.isEmpty()) {
            throw new IllegalArgumentException("Previous language selection is empty; select languages again");
        }
        if (!fixed.isEmpty() && !fixed.contains(AUTO)) {
            if (oldAllowed == null || allowed.containsAll(fixed)) return csv(fixed);
        }
        return oldAllowed == null ? AUTO : normalizeSelection(csv(allowed));
    }

    static String resolve(String[] supported, String selection) {
        String mode = normalizeSelection(selection);
        if (AUTO.equals(mode)) return csv(allowed(supported, null));
        List<String> selected = codes(mode);
        List<String> available = allowed(supported, null);
        if (!available.containsAll(selected)) {
            throw new IllegalArgumentException("Selected languages are not in this model; select languages again");
        }
        return csv(allowed(supported, mode));
    }

    /** Dialog index zero is Auto; checking it excludes every explicit language. */
    static void toggle(boolean[] checked, int index, boolean value) {
        checked[index] = value;
        if (value && index == 0) {
            for (int i = 1; i < checked.length; i++) checked[i] = false;
        } else if (value) {
            checked[0] = false;
        }
    }

    static String fromChecks(List<String> choices, boolean[] checked) {
        if (checked.length != choices.size() + 1) {
            throw new IllegalArgumentException("Invalid language selection");
        }
        List<String> selected = new ArrayList<>();
        if (checked[0]) selected.add(AUTO);
        for (int i = 0; i < choices.size(); i++) {
            if (checked[i + 1]) selected.add(choices.get(i));
        }
        return normalizeSelection(csv(selected));
    }

    static String startLanguage(String langs) {
        return langs.indexOf(',') < 0 ? langs : null;
    }
}
