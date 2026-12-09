package dev.tinyasr.app;

/** Host-JVM regression tests: no Android runtime or model download needed. */
public final class LanguagePolicyTest {
    private static void equal(String expected, String actual) {
        if (expected == null ? actual != null : !expected.equals(actual))
            throw new AssertionError("Expected " + expected + ", got " + actual);
    }

    private static void rejects(Runnable action) {
        try {
            action.run();
            throw new AssertionError("Expected rejected language selection");
        } catch (IllegalArgumentException expected) {
            // In particular, never turn an empty list into native auto/all.
        }
    }

    public static void main(String[] args) {
        String[] pack = {"en", "ru", "uk"};
        equal("en,ru,uk", LanguagePolicy.resolve(pack, null, "auto"));
        equal("en,ru", LanguagePolicy.resolve(pack, "ru,en", "auto"));
        equal("ru", LanguagePolicy.resolve(pack, "ru,en", "ru"));
        equal("en", LanguagePolicy.resolve(pack, "ru,en", "EN"));
        equal("en,ru", LanguagePolicy.resolveCaller(pack, "en,ru", "auto", "uk-UA"));
        equal("ru", LanguagePolicy.resolveCaller(pack, "en,ru", "auto", "ru-RU"));
        equal("ru", LanguagePolicy.resolveCaller(pack, "en,ru", "ru", ""));
        equal("en,ru", LanguagePolicy.resolveCaller(pack, "en,ru", "auto", ""));
        equal("ru", LanguagePolicy.resolve(pack, " RU , ru , unknown ", "auto"));
        equal(null, LanguagePolicy.startLanguage("en,ru"));
        equal("ru", LanguagePolicy.startLanguage("ru"));
        rejects(() -> LanguagePolicy.resolve(pack, "en,ru", "uk"));
        rejects(() -> LanguagePolicy.resolve(pack, "", "auto"));
        rejects(() -> LanguagePolicy.resolve(pack, "es", "auto"));
        rejects(() -> LanguagePolicy.resolve(new String[]{"en"}, "ru", "auto"));
        rejects(() -> LanguagePolicy.resolveCaller(pack, "uk-disabled", "auto", "uk"));
        rejects(() -> LanguagePolicy.resolve(new String[0], null, "auto"));
        System.out.println("LanguagePolicy: 17 regression checks passed");
    }
}
