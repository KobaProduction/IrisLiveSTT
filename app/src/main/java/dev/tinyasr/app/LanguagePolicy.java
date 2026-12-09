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

    static String resolve(String[] supported, String whitelist, String wanted) {
        List<String> available = allowed(supported, whitelist);
        if (wanted == null || AUTO.equalsIgnoreCase(wanted)) return csv(available);
        String code = wanted.toLowerCase(Locale.ROOT);
        if (!available.contains(code)) {
            throw new IllegalArgumentException("Language not enabled in this model: " + wanted);
        }
        return code;
    }

    static String resolveCaller(String[] supported, String whitelist,
                                String configured, String requested) {
        List<String> available = allowed(supported, whitelist);
        if (requested != null) {
            String tag = requested.toLowerCase(Locale.ROOT);
            if (available.contains(tag)) return tag;
            String base = tag.split("[-_]", 2)[0];
            if (available.contains(base)) return base;
        }
        if (configured != null && available.contains(configured.toLowerCase(Locale.ROOT))) {
            return configured.toLowerCase(Locale.ROOT);
        }
        return csv(available);
    }

    static String startLanguage(String langs) {
        return langs.indexOf(',') < 0 ? langs : null;
    }
}
