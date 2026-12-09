package dev.tinyasr.app;

import java.util.Arrays;
import java.util.Collections;

/** Host-JVM regression tests: no Android runtime or model download needed. */
public final class LanguagePolicyTest {
    private static int checks;
    private static void equal(String expected, String actual) {
        if (expected == null ? actual != null : !expected.equals(actual))
            throw new AssertionError("Expected " + expected + ", got " + actual);
        checks++;
    }

    private static void rejects(Runnable action) {
        try {
            action.run();
            throw new AssertionError("Expected rejected language selection");
        } catch (IllegalArgumentException expected) {
            checks++;
        }
    }

    public static void main(String[] args) {
        String[] pack = {"en", "ru", "uk"};
        equal("en,ru,uk", LanguagePolicy.resolve(pack, "auto"));
        equal("en,ru", LanguagePolicy.resolve(pack, "ru,en"));
        equal("ru", LanguagePolicy.resolve(pack, "ru"));
        equal("en", LanguagePolicy.resolve(pack, "EN"));
        equal("uk", LanguagePolicy.resolve(pack, "uk"));
        equal("ru", LanguagePolicy.resolve(pack, " RU , ru "));
        equal(null, LanguagePolicy.startLanguage("en,ru"));
        equal("ru", LanguagePolicy.startLanguage("ru"));
        rejects(() -> LanguagePolicy.resolve(pack, ""));
        rejects(() -> LanguagePolicy.resolve(pack, null));
        rejects(() -> LanguagePolicy.resolve(pack, "es"));
        rejects(() -> LanguagePolicy.resolve(pack, "ru,es"));
        rejects(() -> LanguagePolicy.resolve(pack, "auto,ru"));
        rejects(() -> LanguagePolicy.resolve(new String[0], "auto"));

        // The old Auto + allowlist becomes an explicit subset, not all languages.
        equal("auto", LanguagePolicy.migrate(null, null));
        equal("auto", LanguagePolicy.migrate("auto", null));
        equal("en,ru", LanguagePolicy.migrate("auto", "en,ru"));
        equal("ru", LanguagePolicy.migrate("ru", "en,ru"));
        equal("en", LanguagePolicy.migrate("en", null));
        equal("en,ru", LanguagePolicy.migrate("uk", "en,ru"));
        equal("ru", LanguagePolicy.migrate(null, "ru"));
        rejects(() -> LanguagePolicy.migrate("auto", ""));

        equal("auto", LanguagePolicy.selectionForMode(true, Collections.emptyList()));
        equal("auto", LanguagePolicy.selectionForMode(true, Arrays.asList("en", "ru")));
        equal("ru", LanguagePolicy.selectionForMode(false, Arrays.asList("ru")));
        equal("en,ru", LanguagePolicy.selectionForMode(false, Arrays.asList("en", "ru")));
        equal("uk", LanguagePolicy.selectionForMode(false, Arrays.asList("uk")));
        rejects(() -> LanguagePolicy.selectionForMode(false, Collections.emptyList()));
        rejects(() -> LanguagePolicy.selectionForMode(false, Arrays.asList("auto")));
        rejects(() -> LanguagePolicy.selectionForMode(false, Arrays.asList("auto", "ru")));
        System.out.println("LanguagePolicy: " + checks + " regression checks passed");
    }
}
