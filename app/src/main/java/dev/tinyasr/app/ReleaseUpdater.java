package dev.tinyasr.app;

import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.content.pm.Signature;
import android.net.Uri;
import android.os.Build;
import android.provider.Settings;
import android.util.Xml;
import org.xmlpull.v1.XmlPullParser;
import java.io.StringReader;
import java.io.IOException;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.security.MessageDigest;
import java.util.Arrays;
import java.util.concurrent.atomic.AtomicBoolean;

/** Explicit, user-initiated updater for signed Koba Speech GitHub previews.
 * Nothing is fetched in the background without tapping Check updates. */
final class ReleaseUpdater {
    private static final String RELEASES =
            "https://api.github.com/repos/KobaProduction/tinyasr/releases?per_page=20";
    private static final String ATOM = "https://github.com/KobaProduction/tinyasr/releases.atom";
    private static final String DOWNLOADS = "https://github.com/KobaProduction/tinyasr/releases/download/";
    private static final long MAX_APK_BYTES = 250L * 1024 * 1024;
    private static final int TIMEOUT_MS = 25_000;

    interface Progress { void received(long bytes, long total); }

    static final class Release {
        final String tag, url, sha256;
        final long size;
        Release(String tag, String url, String sha256, long size) {
            this.tag = tag;
            this.url = url;
            this.sha256 = sha256;
            this.size = size;
        }
    }

    private ReleaseUpdater() {}

    static Release findLatest(String applicationId) throws Exception {
        try {
            return findLatestFromApi(applicationId);
        } catch (IOException apiError) {
            // Some mobile DNS configurations resolve github.com but not
            // api.github.com. The public Atom feed needs no API hostname.
            try {
                return findLatestFromAtom(applicationId);
            } catch (Exception atomError) {
                apiError.addSuppressed(atomError);
                throw new IOException("GitHub API and release feed could not be reached. Check internet and DNS.",
                        apiError);
            }
        }
    }

    private static Release findLatestFromApi(String applicationId) throws Exception {
        String assetName = UpdateRules.assetName(applicationId);
        JSONObject latest = null;
        String date = "";
        JSONArray releases = new JSONArray(readJson(RELEASES));
        for (int i = 0; i < releases.length(); i++) {
            JSONObject release = releases.getJSONObject(i);
            String tag = release.optString("tag_name");
            String when = release.optString("published_at", "");
            if (release.optBoolean("draft") || !UpdateRules.releaseTag(tag)
                    || when.isEmpty() || when.compareTo(date) <= 0) continue;
            JSONArray assets = release.optJSONArray("assets");
            if (assets == null) continue;
            for (int j = 0; j < assets.length(); j++) {
                JSONObject asset = assets.getJSONObject(j);
                if (!assetName.equals(asset.optString("name"))) continue;
                long size = asset.optLong("size");
                String digest = asset.optString("digest");
                String url = asset.optString("browser_download_url");
                if (size <= 0 || size > MAX_APK_BYTES) continue;
                UpdateRules.sha256(digest);
                checkUrl(url, false);
                if (!url.startsWith("https://github.com/KobaProduction/tinyasr/releases/download/" + tag + "/"))
                    continue;
                latest = new JSONObject().put("tag", tag).put("url", url)
                        .put("digest", digest).put("size", size);
                date = when;
            }
        }
        if (latest == null) throw new IllegalStateException("No signed Koba Speech release found");
        return new Release(latest.getString("tag"), latest.getString("url"),
                UpdateRules.sha256(latest.getString("digest")), latest.getLong("size"));
    }

    /** Backup release lookup on github.com when the API host cannot resolve.
     * The checksum file is read from the same exact release. The downloaded
     * APK must still match both its digest and the installed signing identity. */
    private static Release findLatestFromAtom(String applicationId) throws Exception {
        String asset = UpdateRules.assetName(applicationId);
        XmlPullParser parser = Xml.newPullParser();
        parser.setInput(new StringReader(readText(ATOM)));
        String newestTag = null;
        String newestDate = "";
        String candidateTag = null;
        String candidateDate = "";
        boolean entry = false;
        for (int event = parser.getEventType(); event != XmlPullParser.END_DOCUMENT;
                event = parser.next()) {
            if (event == XmlPullParser.START_TAG) {
                String tag = parser.getName();
                if ("entry".equals(tag)) {
                    entry = true;
                    candidateTag = null;
                    candidateDate = "";
                } else if (entry && "link".equals(tag)
                        && "alternate".equals(parser.getAttributeValue(null, "rel"))) {
                    String href = parser.getAttributeValue(null, "href");
                    String prefix = "https://github.com/KobaProduction/tinyasr/releases/tag/";
                    if (href != null && href.startsWith(prefix)) {
                        String value = href.substring(prefix.length());
                        if (UpdateRules.releaseTag(value)) candidateTag = value;
                    }
                } else if (entry && "updated".equals(tag)) {
                    candidateDate = parser.nextText();
                }
            } else if (event == XmlPullParser.END_TAG && "entry".equals(parser.getName())) {
                if (candidateTag != null && candidateDate.compareTo(newestDate) > 0) {
                    newestTag = candidateTag;
                    newestDate = candidateDate;
                }
                entry = false;
            }
        }
        if (newestTag == null) throw new IOException("No Koba Speech preview in release feed");
        String checksumText = readText(DOWNLOADS + newestTag + "/checksums.txt");
        String digest = UpdateRules.checksumFor(checksumText, asset);
        String url = DOWNLOADS + newestTag + "/" + asset;
        checkUrl(url, false);
        // Atom has no asset length; enforce our 250 MiB bound and SHA-256
        // during download even when Content-Length is absent.
        return new Release(newestTag, url, digest, -1L);
    }

    private static String readJson(String url) throws Exception {
        return readText(url);
    }

    private static String readText(String url) throws Exception {
        HttpURLConnection conn = open(url, url.startsWith("https://api.github.com/"));
        try (InputStream input = conn.getInputStream();
             ByteArrayOutputStream out = new ByteArrayOutputStream()) {
            byte[] buf = new byte[8192];
            int n;
            while ((n = input.read(buf)) != -1) {
                if (out.size() + n > 3_000_000) throw new IllegalStateException("Release list too large");
                out.write(buf, 0, n);
            }
            return out.toString("UTF-8");
        } finally { conn.disconnect(); }
    }

    private static HttpURLConnection open(String value, boolean api) throws Exception {
        URL url = new URL(value);
        for (int redirects = 0; redirects < 6; redirects++) {
            checkUrl(url.toString(), api && redirects == 0);
            HttpURLConnection conn = (HttpURLConnection) url.openConnection();
            conn.setInstanceFollowRedirects(false);
            conn.setConnectTimeout(TIMEOUT_MS);
            conn.setReadTimeout(TIMEOUT_MS);
            conn.setRequestProperty("User-Agent", "Koba-Speech-Android-Updater");
            conn.setRequestProperty("Accept", api ? "application/vnd.github+json" : "application/octet-stream");
            int code = conn.getResponseCode();
            if (code == 200) return conn;
            if (code == 301 || code == 302 || code == 303 || code == 307 || code == 308) {
                String location = conn.getHeaderField("Location");
                conn.disconnect();
                if (location == null) throw new IllegalStateException("Missing release redirect");
                url = new URL(url, location);
                continue;
            }
            conn.disconnect();
            throw new IllegalStateException("GitHub HTTP " + code);
        }
        throw new IllegalStateException("Too many download redirects");
    }

    private static void checkUrl(String value, boolean api) throws Exception {
        URL url = new URL(value);
        if (!"https".equalsIgnoreCase(url.getProtocol()))
            throw new SecurityException("Only HTTPS downloads are allowed");
        String host = url.getHost().toLowerCase(java.util.Locale.ROOT);
        if (!(host.equals("github.com") || host.equals("api.github.com")
                || host.equals("release-assets.githubusercontent.com")
                || host.equals("objects.githubusercontent.com")))
            throw new SecurityException("Unexpected update host");
        if (api && !host.equals("api.github.com"))
            throw new SecurityException("GitHub API host mismatch");
    }

    static File download(Context context, Release release, Progress progress,
                         AtomicBoolean cancelled) throws Exception {
        File output = new File(context.getCacheDir(), "koba-speech-update.apk");
        File temporary = new File(context.getCacheDir(), "koba-speech-update.download.apk");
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
            verifyApk(context, temporary);
            if (output.exists() && !output.delete()) throw new IllegalStateException("Cannot replace old APK");
            if (!temporary.renameTo(output)) throw new IllegalStateException("Cannot finalize downloaded APK");
            return output;
        } finally {
            if (temporary.exists()) temporary.delete();
        }
    }

    @SuppressWarnings("deprecation")
    static void verifyApk(Context context, File apk) throws Exception {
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
        Signature[] a = signatures(archive), b = signatures(installed);
        if (a == null || b == null || a.length != 1 || b.length != 1 || !Arrays.equals(a, b))
            throw new SecurityException("APK signing identity differs from installed Koba Speech");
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
