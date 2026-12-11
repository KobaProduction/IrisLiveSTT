package dev.tinyasr.app;

/** Android-free release identity policy for automatically numbered 0.1.N
 * Stable and rolling Nightly releases. Clean installation: no legacy bridge. */
final class UpdateRules {
    static final int VERSION_CODE_BASE = 0;
    static final int MAX_ANDROID_VERSION_CODE = 2_100_000_000;

    private UpdateRules() {}

    static boolean validVersion(String version) {
        if (version == null || !version.matches("(?:0|[1-9][0-9]{0,3})\\.(?:0|[1-9][0-9]{0,2})\\.[1-9][0-9]{0,2}")) {
            return false;
        }
        return Integer.parseInt(version.substring(0, version.indexOf('.'))) <= 2099;
    }

    static int revision(String version) {
        if (!validVersion(version)) throw new IllegalArgumentException("Invalid X.Y.N");
        return Integer.parseInt(version.substring(version.lastIndexOf('.') + 1));
    }

    static int versionOrder(String version) {
        if (!validVersion(version)) throw new IllegalArgumentException("Invalid X.Y.N");
        String[] parts = version.split("\\.");
        return Integer.parseInt(parts[0]) * 1_000_000
                + Integer.parseInt(parts[1]) * 1_000 + Integer.parseInt(parts[2]);
    }

    static boolean validChannel(String channel) {
        return "stable".equals(channel) || "nightly".equals(channel);
    }

    static boolean releaseTag(String tag, String channel, String version) {
        if (!validVersion(version)) return false;
        return "nightly".equals(channel) ? "nightly".equals(tag)
                : "stable".equals(channel) && ("v" + version).equals(tag);
    }

    static boolean validCommit(String commit) {
        return commit != null && commit.matches("[a-f0-9]{40}");
    }

    static int versionCode(String channel, int sequence) {
        long code = 2L * sequence + ("stable".equals(channel) ? 1L : 0L);
        if (!validChannel(channel) || sequence <= 0 || code > MAX_ANDROID_VERSION_CODE) {
            throw new IllegalArgumentException("Invalid Android release sequence");
        }
        return (int) code;
    }

    static boolean validIdentity(String channel, String version,
                                 int sequence, int revision, String commit) {
        return validChannel(channel) && validVersion(version)
                && sequence == revision(version) && validCommit(commit)
                && ("stable".equals(channel) ? revision == 0 : revision == sequence);
    }

    static String packageName(String channel, boolean core) {
        if (!validChannel(channel)) throw new IllegalArgumentException("Invalid channel");
        return "dev.tinyasr.app" + ("nightly".equals(channel) ? ".nightly" : "")
                + (core ? ".core" : "");
    }

    static boolean validPackage(String channel, String packageId) {
        return validChannel(channel)
                && (packageName(channel, false).equals(packageId)
                    || packageName(channel, true).equals(packageId));
    }

    static String assetName(String channel, String version, int revision, String applicationId) {
        if (!validPackage(channel, applicationId) || !validVersion(version)
                || ("nightly".equals(channel) ? revision != revision(version) : revision != 0)) {
            throw new IllegalArgumentException("Invalid channel/package/build");
        }
        String base = "IrisLiveSTT-" + ("nightly".equals(channel) ? "nightly-" : "") + version;
        return base + (applicationId.endsWith(".core") ? "-android-core.apk" : "-android.apk");
    }

    static String windowsAssetName(String channel, String version, int revision) {
        if (!validChannel(channel) || !validVersion(version)
                || ("nightly".equals(channel) ? revision != revision(version) : revision != 0)) {
            throw new IllegalArgumentException("Invalid Windows release build");
        }
        return "IrisLiveSTT-" + ("nightly".equals(channel) ? "nightly-" : "")
                + version + "-windows-x64-setup.exe";
    }

    static boolean newer(String installedChannel, String installedVersion,
                         int installedSequence, long installedCode,
                         String availableChannel, String availableVersion,
                         int availableSequence, int availableCode) {
        return validChannel(installedChannel) && installedChannel.equals(availableChannel)
                && validVersion(installedVersion) && validVersion(availableVersion)
                && availableCode > installedCode && availableSequence > installedSequence
                && versionOrder(availableVersion) > versionOrder(installedVersion);
    }

    static String display(String channel, String version, int revision) {
        if (!validChannel(channel) || !validVersion(version)
                || ("nightly".equals(channel) ? revision != revision(version) : revision != 0)) {
            throw new IllegalArgumentException("Invalid version");
        }
        return "nightly".equals(channel) ? "Nightly " + version : version + " · Stable";
    }

    static String sha256(String digest) {
        if (digest == null || !digest.matches("sha256:[a-f0-9]{64}")) {
            throw new IllegalArgumentException("Release APK is missing a trusted SHA-256 digest");
        }
        return digest.substring("sha256:".length());
    }
}
