package dev.tinyasr.app;

/** Pure release metadata checks, used before any APK is downloaded. */
final class UpdateRules {
    private UpdateRules() {}
    static boolean releaseTag(String tag) {
        return tag != null && tag.matches("koba-v[0-9]+\\.[0-9]+[-.][A-Za-z0-9._-]+");
    }
    static String assetName(String applicationId) {
        if ("dev.tinyasr.app".equals(applicationId)) return "tinyasr-full-debug.apk";
        if ("dev.tinyasr.app.core".equals(applicationId)) return "tinyasr-core-debug.apk";
        throw new IllegalArgumentException("Unsupported Koba Speech package ID");
    }
    static String sha256(String digest) {
        if (digest == null || !digest.matches("sha256:[a-f0-9]{64}")) {
            throw new IllegalArgumentException("Release APK is missing a trusted SHA-256 digest");
        }
        return digest.substring("sha256:".length());
    }
    static boolean newer(int installed, long candidate) {
        return candidate > installed;
    }
}
