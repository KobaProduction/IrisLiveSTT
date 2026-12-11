package dev.tinyasr.app;

/** Android-free release identity policy, aligned with the Iris Live STT Rust
 * domain and Blazer's Stable/Nightly versioning. */
final class UpdateRules {
    static final int VERSION_CODE_BASE = 1000;
    static final int MAX_ANDROID_VERSION_CODE = 2_100_000_000;

    private UpdateRules() {}

    static boolean validVersion(String version) {
        if (version == null) return false;
        // Parse the historical 2.2 installation identity so an old signed
        // APK can be recognized without publishing any old Preview releases.
        if ("2.2".equals(version)) return true;
        return version.matches("(?:0|[1-9][0-9]{0,3})\\.(?:0|[1-9][0-9]{0,2})\\.(?:0|[1-9][0-9]{0,2})")
                && Integer.parseInt(version.substring(0, version.indexOf('.'))) <= 2099;
    }

    static int versionOrder(String version) {
        if (!validVersion(version)) throw new IllegalArgumentException("Invalid X.Y.Z version");
        String[] parts = version.split("\\.");
        int major = Integer.parseInt(parts[0]);
        int minor = Integer.parseInt(parts[1]);
        int patch = parts.length == 2 ? 0 : Integer.parseInt(parts[2]);
        return major * 1_000_000 + minor * 1_000 + patch;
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
        long computed = (long) VERSION_CODE_BASE + 2L * sequence
                + ("stable".equals(channel) ? 1L : 0L);
        if (!validChannel(channel) || sequence <= 0
                || computed < 1 || computed > MAX_ANDROID_VERSION_CODE) {
            throw new IllegalArgumentException("Invalid Android release sequence");
        }
        return (int) computed;
    }

    static boolean validIdentity(String channel, String version,
                                 int sequence, int revision, String commit) {
        return validChannel(channel) && validVersion(version)
                && validCommit(commit) && sequence > 0
                && ("stable".equals(channel) ? revision == 0
                    : revision > 0 && revision <= sequence);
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
                || ("stable".equals(channel) ? revision != 0 : revision <= 0)) {
            throw new IllegalArgumentException("Invalid channel/package/revision");
        }
        boolean core = applicationId.endsWith(".core");
        String base = "IrisLiveSTT-" + ("nightly".equals(channel)
                ? "nightly-" + version + "." + revision : version);
        return base + (core ? "-android-core.apk" : "-android.apk");
    }

    static String windowsAssetName(String channel, String version, int revision) {
        if (!validVersion(version) || !validChannel(channel)
                || ("stable".equals(channel) ? revision != 0 : revision <= 0)) {
            throw new IllegalArgumentException("Invalid Windows release identity");
        }
        String base = "IrisLiveSTT-" + ("nightly".equals(channel)
                ? "nightly-" + version + "." + revision : version);
        return base + "-windows-x64-setup.exe";
    }

    static boolean legacyBridgeTag(String tag) {
        return tag != null && tag.matches("koba-v2\\.2-voice-preview\\.(?:1[0-9]|[2-9][0-9]+)");
    }

    static boolean newer(String installedChannel, String installedVersion,
                         int installedSequence, long installedCode,
                         boolean installedBridge, String availableChannel, String availableVersion,
                         int availableSequence, int availableCode) {
        if (!validChannel(installedChannel) || !installedChannel.equals(availableChannel)
                || !validVersion(installedVersion) || !validVersion(availableVersion)
                || availableCode <= installedCode
                || versionOrder(availableVersion) < versionOrder(installedVersion)) return false;
        if ("nightly".equals(availableChannel)) return availableSequence > installedSequence;
        if (versionOrder(availableVersion) > versionOrder(installedVersion)) return true;
        // Only an explicitly marked pre-Stable migration bridge may move to
        // the first immutable Stable tag with the same X.Y.Z version.
        return installedBridge && versionOrder(availableVersion) == versionOrder(installedVersion)
                && availableSequence > installedSequence;
    }

    static String display(String channel, String version, int revision) {
        if (!validChannel(channel) || !validVersion(version))
            throw new IllegalArgumentException("Invalid version");
        return "nightly".equals(channel) ? "Nightly " + version + "." + revision
                : version + " · Stable";
    }

    static String sha256(String digest) {
        if (digest == null || !digest.matches("sha256:[a-f0-9]{64}")) {
            throw new IllegalArgumentException("Release APK is missing a trusted SHA-256 digest");
        }
        return digest.substring("sha256:".length());
    }
}
