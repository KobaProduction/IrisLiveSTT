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
    /** Accept only an exact asset name from GitHub's published checksums.txt. */
    static String checksumFor(String listing, String filename) {
        if (listing != null) {
            for (String line : listing.split("\\r?\\n")) {
                String[] parts = line.trim().split("\\s+", 2);
                if (parts.length == 2 && parts[0].matches("[a-f0-9]{64}")
                        && parts[1].trim().replaceFirst("^\\*", "").equals(filename)) {
                    return parts[0];
                }
            }
        }
        throw new IllegalArgumentException("Release checksum is missing or invalid");
    }

    static boolean newer(int installed, long candidate) {
        return candidate > installed;
    }
}
