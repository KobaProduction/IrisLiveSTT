package dev.tinyasr.app;

import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.content.pm.Signature;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.provider.Settings;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.security.MessageDigest;
import java.util.Arrays;
import java.util.concurrent.atomic.AtomicBoolean;

/** GitHub release/manifest reader and verified Android installer staging.
 * Uses Blazer-like channel-specific versioned builds; never polls in background. */
final class ReleaseUpdater {
    private static final String API =
            "https://api.github.com/repos/KobaProduction/IrisLiveSTT/releases/";
    private static final String DOWNLOADS =
            "https://github.com/KobaProduction/IrisLiveSTT/releases/download/";
    private static final long MAX_APK_BYTES = 256L * 1024 * 1024;
    private static final long MAX_WINDOWS_SETUP_BYTES = 512L * 1024 * 1024;
    private static final int MAX_MANIFEST_BYTES = 16 * 1024;
    private static final int TIMEOUT_MS = 25_000;

    interface Progress { void received(long bytes, long total); }

    static final class Release {
        final String tag, display, url, sha256;
        final long size;
        final int versionCode;
        Release(String tag, String display, String url, String sha256, long size, int versionCode) {
            this.tag = tag;
            this.display = display;
            this.url = url;
            this.sha256 = sha256;
            this.size = size;
            this.versionCode = versionCode;
        }
    }

    private static final class Installed {
        final String channel, version, commit;
        final int sequence;
        final long versionCode;
        final boolean legacyBridge;
        Installed(String channel, String version, int sequence, String commit, long code,
                  boolean legacyBridge) {
            this.channel = channel;
            this.version = version;
            this.sequence = sequence;
            this.commit = commit;
            this.versionCode = code;
            this.legacyBridge = legacyBridge;
        }
    }

    private static final class Asset {
        final String name, url, sha256;
        final long size;
        Asset(String name, String url, String sha256, long size) {
            this.name = name;
            this.url = url;
            this.sha256 = sha256;
            this.size = size;
        }
    }

    private ReleaseUpdater() {}

    /** AAPT may encode placeholder numerals as integers or strings depending
     * on how Android packaging materializes the application meta-data. */
    private static int readIntMetadata(Bundle metadata, String key) {
        if (metadata == null || !metadata.containsKey(key)) return 0;
        Object value = metadata.get(key);
        if (value instanceof Integer) return (Integer) value;
        if (value instanceof Long) {
            long number = (Long) value;
            if (number >= 0 && number <= Integer.MAX_VALUE) return (int) number;
        }
        if (value instanceof String && ((String) value).matches("[0-9]{1,10}")) {
            try { return Integer.parseInt((String) value); }
            catch (NumberFormatException ignored) { /* Incorrect version metadata. */ }
        }
        throw new IllegalStateException("Malformed installed release metadata");
    }

    /** Read channel from installed package metadata; the system package ID and
     * signature are verified again before Android is asked to install. */
    private static Installed installed(Context context) throws Exception {
        PackageInfo info = context.getPackageManager().getPackageInfo(
                context.getPackageName(), PackageManager.GET_META_DATA);
        Bundle metadata = info.applicationInfo == null ? null : info.applicationInfo.metaData;
        // Preview 9 predates channel metadata, but shares the Stable package ID.
        String channel = metadata == null ? "stable"
                : metadata.getString("dev.tinyasr.app.release_channel", "stable");
        if (!UpdateRules.validChannel(channel)
                || !UpdateRules.validPackage(channel, context.getPackageName())) {
            throw new IllegalStateException("Update channel is not configured in this build");
        }
        String name = info.versionName == null ? "" : info.versionName;
        if (name.endsWith("-core")) name = name.substring(0, name.length() - 5);
        if (!UpdateRules.validVersion(name)) throw new IllegalStateException("Unknown installed version");
        int sequence = readIntMetadata(metadata, "dev.tinyasr.app.release_sequence");
        int revision = readIntMetadata(metadata, "dev.tinyasr.app.release_revision");
        String commit = metadata == null ? ""
                : metadata.getString("dev.tinyasr.app.release_commit", "");
        if (commit.startsWith("git:")) commit = commit.substring(4);
        long code = Build.VERSION.SDK_INT >= 28 ? info.getLongVersionCode() : info.versionCode;
        if (sequence > 0 && (!UpdateRules.validIdentity(channel, name,
                sequence, revision, commit)
                || code != UpdateRules.versionCode(channel, sequence))) {
            throw new IllegalStateException("Installed release identity is inconsistent");
        }
        boolean legacyBridge = UpdateRules.legacyBridgeTag(
                context.getString(R.string.built_release_tag));
        if (legacyBridge && (!"stable".equals(channel) || sequence <= 0)) {
            throw new IllegalStateException("Legacy bridge identity is inconsistent");
        }
        return new Installed(channel, name, sequence, commit, code, legacyBridge);
    }

    /** Only explicit user interaction calls this method; no network on startup. */
    static Release findLatest(Context context) throws Exception {
        Installed current = installed(context);
        String endpoint = "nightly".equals(current.channel) ? "tags/nightly" : "latest";
        JSONObject release;
        try {
            release = readJson(API + endpoint);
        } catch (IOException missing) {
            if ("GitHub HTTP 404".equals(missing.getMessage())) return null;
            throw missing;
        }
        String tag = release.getString("tag_name");
        if (release.optBoolean("draft")
                || release.optBoolean("prerelease") != "nightly".equals(current.channel)) {
            throw new IOException("GitHub release channel mismatch");
        }
        JSONArray assets = release.getJSONArray("assets");
        Asset manifestAsset = asset(assets, "release-manifest.json", tag, MAX_MANIFEST_BYTES);
        if (manifestAsset == null) return null;
        JSONObject manifest = new JSONObject(readVerifiedAsset(manifestAsset, MAX_MANIFEST_BYTES));
        return parseManifest(context, current, manifest, assets, tag);
    }

    private static Release parseManifest(Context context, Installed current,
                                         JSONObject data, JSONArray assets, String tag) throws Exception {
        if (data.length() != 6 || data.getInt("schema") != 3) {
            throw new IOException("Unsupported Iris Live STT update manifest");
        }
        String channel = data.getString("channel");
        String version = data.getString("version");
        String commit = data.getString("commit");
        int sequence = data.getInt("sequence");
        int revision = "nightly".equals(channel) ? parseRevision(data, assets) : 0;
        if (!channel.equals(current.channel)
                || !UpdateRules.releaseTag(tag, channel, version)
                || !UpdateRules.validIdentity(channel, version, sequence, revision, commit)) {
            throw new IOException("Invalid channel, version or release commit");
        }
        JSONObject packages = data.getJSONObject("packages");
        if (packages.length() != 3 || !packages.has("android")
                || !packages.has("android-core") || !packages.has("windows-x86_64")) {
            throw new IOException("Incomplete cross-platform release package manifest");
        }
        String expectedName = UpdateRules.assetName(channel, version, revision, context.getPackageName());
        String key = context.getPackageName().endsWith(".core") ? "android-core" : "android";
        JSONObject candidate = packages.getJSONObject(key);
        int expectedCode = UpdateRules.versionCode(channel, sequence);
        Asset selected = validatePackage(candidate, assets, expectedName, tag, expectedCode);
        // Both variants must bind to the same release identity.
        String otherKey = "android".equals(key) ? "android-core" : "android";
        String otherPackage = UpdateRules.packageName(channel, "android-core".equals(otherKey));
        String otherName = UpdateRules.assetName(channel, version, revision, otherPackage);
        validatePackage(packages.getJSONObject(otherKey), assets, otherName, tag, expectedCode);
        validateWindowsPackage(packages.getJSONObject("windows-x86_64"), assets,
                UpdateRules.windowsAssetName(channel, version, revision), tag);
        if (!UpdateRules.newer(current.channel, current.version, current.sequence,
                current.versionCode, current.legacyBridge, channel, version, sequence, expectedCode)) {
            return null;
        }
        if (!commit.equals(current.commit) && expectedCode > current.versionCode) {
            return new Release(tag, UpdateRules.display(channel, version, revision),
                    selected.url, selected.sha256, selected.size, expectedCode);
        }
        return null;
    }

    /** The revision is encoded in the published nightly package name, as in Blazer. */
    private static int parseRevision(JSONObject manifest, JSONArray assets) throws Exception {
        String version = manifest.getString("version");
        String prefix = "IrisLiveSTT-nightly-" + version + ".";
        for (int i = 0; i < assets.length(); i++) {
            String name = assets.getJSONObject(i).optString("name");
            if (name.startsWith(prefix) && name.endsWith("-android.apk")) {
                String revision = name.substring(prefix.length(), name.length() - "-android.apk".length());
                if (revision.matches("[1-9][0-9]{0,8}")) return Integer.parseInt(revision);
            }
        }
        throw new IOException("Nightly revision missing from signed asset identity");
    }

    private static Asset validatePackage(JSONObject metadata, JSONArray assets, String name,
                                         String tag, int code) throws Exception {
        if (metadata.length() != 4 || !metadata.getString("name").equals(name)
                || metadata.getInt("version_code") != code) {
            throw new IOException("APK package identity mismatch");
        }
        long size = metadata.getLong("size");
        String digest = metadata.getString("sha256");
        Asset asset = asset(assets, name, tag, MAX_APK_BYTES);
        if (asset == null || asset.size != size || !asset.sha256.equals(digest)) {
            throw new IOException("APK size or digest does not match GitHub release");
        }
        return asset;
    }

    private static void validateWindowsPackage(JSONObject metadata, JSONArray assets,
                                               String name, String tag) throws Exception {
        if (metadata.length() != 3 || !name.equals(metadata.getString("name"))) {
            throw new IOException("Windows package name differs from release identity");
        }
        Asset setup = asset(assets, name, tag, MAX_WINDOWS_SETUP_BYTES);
        if (setup == null || setup.size != metadata.getLong("size")
                || !setup.sha256.equals(metadata.getString("sha256"))) {
            throw new IOException("Windows Setup is missing or differs from the release manifest");
        }
    }

    private static Asset asset(JSONArray assets, String name, String tag, long maximum) throws Exception {
        Asset selected = null;
        for (int i = 0; i < assets.length(); i++) {
            JSONObject row = assets.getJSONObject(i);
            if (!name.equals(row.optString("name"))) continue;
            if (selected != null) throw new IOException("Duplicate release asset");
            String url = row.getString("browser_download_url");
            long size = row.getLong("size");
            if (!"uploaded".equals(row.optString("state"))
                    || !url.equals(DOWNLOADS + tag + "/" + name)
                    || size <= 0 || size > maximum) {
                throw new IOException("Unexpected GitHub release asset");
            }
            String sha = UpdateRules.sha256(row.getString("digest"));
            selected = new Asset(name, url, sha, size);
        }
        return selected;
    }

    private static String readVerifiedAsset(Asset asset, int maximum) throws Exception {
        byte[] content = readBytes(asset.url, maximum);
        if (content.length != asset.size || !hex(content).equals(asset.sha256)) {
            throw new SecurityException("Release manifest hash mismatch");
        }
        return new String(content, java.nio.charset.StandardCharsets.UTF_8);
    }

    private static String hex(byte[] content) throws Exception {
        byte[] value = MessageDigest.getInstance("SHA-256").digest(content);
        StringBuilder out = new StringBuilder(64);
        for (byte b : value) out.append(String.format(java.util.Locale.ROOT, "%02x", b & 255));
        return out.toString();
    }

    private static JSONObject readJson(String url) throws Exception {
        return new JSONObject(new String(readBytes(url, 512 * 1024),
                java.nio.charset.StandardCharsets.UTF_8));
    }

    private static byte[] readBytes(String url, int maxBytes) throws Exception {
        HttpURLConnection conn = open(url, false);
        try (InputStream input = conn.getInputStream();
             ByteArrayOutputStream buffer = new ByteArrayOutputStream()) {
            byte[] data = new byte[8192];
            int n;
            while ((n = input.read(data)) != -1) {
                if (buffer.size() + n > maxBytes) throw new IOException("Release metadata too large");
                buffer.write(data, 0, n);
            }
            return buffer.toByteArray();
        } finally { conn.disconnect(); }
    }

    private static HttpURLConnection open(String value, boolean ignored) throws Exception {
        URL url = new URL(value);
        for (int redirects = 0; redirects < 6; redirects++) {
            checkUrl(url.toString());
            HttpURLConnection conn = (HttpURLConnection) url.openConnection();
            conn.setInstanceFollowRedirects(false);
            conn.setConnectTimeout(TIMEOUT_MS);
            conn.setReadTimeout(TIMEOUT_MS);
            conn.setRequestProperty("User-Agent", "IrisLiveSTT-Android-Updater");
            conn.setRequestProperty("Accept", "application/vnd.github+json");
            int code = conn.getResponseCode();
            if (code == 200) return conn;
            if (code == 301 || code == 302 || code == 303 || code == 307 || code == 308) {
                String location = conn.getHeaderField("Location");
                conn.disconnect();
                if (location == null) throw new IOException("Missing GitHub redirect");
                url = new URL(url, location);
                continue;
            }
            conn.disconnect();
            throw new IOException("GitHub HTTP " + code);
        }
        throw new IOException("Too many download redirects");
    }

    private static void checkUrl(String value) throws Exception {
        URL url = new URL(value);
        if (!"https".equalsIgnoreCase(url.getProtocol()))
            throw new SecurityException("Only HTTPS downloads are allowed");
        String host = url.getHost().toLowerCase(java.util.Locale.ROOT);
        if (url.getUserInfo() != null || url.getRef() != null
                || (url.getPort() != -1 && url.getPort() != 443)) {
            throw new SecurityException("Unexpected update URL authority");
        }
        if (!(host.equals("github.com") || host.equals("api.github.com")
                || host.equals("release-assets.githubusercontent.com")
                || host.equals("objects.githubusercontent.com")))
            throw new SecurityException("Unexpected update host");
    }

    static File download(Context context, Release release, Progress progress,
                         AtomicBoolean cancelled) throws Exception {
        File output = new File(context.getCacheDir(), "iris-live-stt-update.apk");
        File temporary = new File(context.getCacheDir(), "iris-live-stt-update.download.apk");
        if (temporary.exists() && !temporary.delete())
            throw new IllegalStateException("Cannot reset previous download");
        try {
            MessageDigest digest = MessageDigest.getInstance("SHA-256");
            long received = 0;
            HttpURLConnection conn = open(release.url, false);
            try (InputStream input = conn.getInputStream();
                 FileOutputStream out = new FileOutputStream(temporary)) {
                byte[] buf = new byte[64 * 1024];
                int n;
                while ((n = input.read(buf)) != -1) {
                    if (cancelled != null && cancelled.get())
                        throw new IOException("Download cancelled");
                    received += n;
                    if (received > MAX_APK_BYTES || (release.size > 0 && received > release.size))
                        throw new SecurityException("Release APK exceeds expected size");
                    out.write(buf, 0, n);
                    digest.update(buf, 0, n);
                    if (progress != null) progress.received(received, release.size);
                }
                out.getFD().sync();
            } finally { conn.disconnect(); }
            if (release.size > 0 && received != release.size)
                throw new SecurityException("Incomplete APK download");
            if (received == 0) throw new SecurityException("Empty APK download");
            StringBuilder hex = new StringBuilder(64);
            for (byte b : digest.digest()) hex.append(String.format(java.util.Locale.ROOT, "%02x", b & 0xff));
            if (!release.sha256.equals(hex.toString()))
                throw new SecurityException("APK SHA-256 does not match GitHub release");
            verifyApk(context, temporary, release.versionCode);
            if (output.exists() && !output.delete()) throw new IllegalStateException("Cannot replace old APK");
            if (!temporary.renameTo(output)) throw new IllegalStateException("Cannot finalize downloaded APK");
            return output;
        } finally {
            if (temporary.exists()) temporary.delete();
        }
    }

    @SuppressWarnings("deprecation")
    static void verifyApk(Context context, File apk) throws Exception {
        verifyApk(context, apk, -1);
    }

    @SuppressWarnings("deprecation")
    static void verifyApk(Context context, File apk, int expectedCode) throws Exception {
        PackageManager pm = context.getPackageManager();
        // Some OEM Android 13 builds need both flags for APK archives.
        int flags = PackageManager.GET_SIGNATURES;
        if (Build.VERSION.SDK_INT >= 28) flags |= PackageManager.GET_SIGNING_CERTIFICATES;
        PackageInfo archive = pm.getPackageArchiveInfo(apk.getAbsolutePath(), flags);
        PackageInfo installed = pm.getPackageInfo(context.getPackageName(), flags);
        if (archive == null || !context.getPackageName().equals(archive.packageName))
            throw new SecurityException("Downloaded APK has another package ID");
        long incoming = Build.VERSION.SDK_INT >= 28 ? archive.getLongVersionCode() : archive.versionCode;
        long current = Build.VERSION.SDK_INT >= 28 ? installed.getLongVersionCode() : installed.versionCode;
        if (incoming <= current) throw new IllegalStateException("Installed version is already up to date");
        if (expectedCode > 0 && incoming != expectedCode)
            throw new SecurityException("APK version differs from the release manifest");
        Signature[] a = signatures(archive), b = signatures(installed);
        if (a == null || b == null || a.length != 1 || b.length != 1 || !Arrays.equals(a, b))
            throw new SecurityException("APK signing identity differs from installed Iris Live STT");
    }

    @SuppressWarnings("deprecation")
    private static Signature[] signatures(PackageInfo info) {
        if (Build.VERSION.SDK_INT >= 28 && info.signingInfo != null)
            return info.signingInfo.getApkContentsSigners();
        return info.signatures;
    }

    static boolean requestInstallAccess(Activity activity) {
        if (Build.VERSION.SDK_INT >= 26 && !activity.getPackageManager().canRequestPackageInstalls()) {
            Intent settings = new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                    Uri.parse("package:" + activity.getPackageName()));
            activity.startActivity(settings);
            return false;
        }
        return true;
    }

    static void launchInstaller(Activity activity, File apk) {
        Uri uri = FileProvider.getUriForFile(activity, apk);
        Intent install = new Intent(Intent.ACTION_VIEW);
        install.setDataAndType(uri, "application/vnd.android.package-archive");
        install.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        activity.startActivity(install);
    }
}
