package dev.tinyasr.app;
public final class UpdateRulesTest {
    private static void ok(boolean b) { if (!b) throw new AssertionError(); }
    public static void main(String[] args) {
        ok(UpdateRules.releaseTag("koba-v2.2-voice-preview.2"));
        ok(UpdateRules.releaseTag("koba-v3.0-release"));
        ok(!UpdateRules.releaseTag("v2.2"));
        ok(!UpdateRules.releaseTag("koba-v2.2"));
        ok("tinyasr-full-debug.apk".equals(UpdateRules.assetName("dev.tinyasr.app")));
        ok("tinyasr-core-debug.apk".equals(UpdateRules.assetName("dev.tinyasr.app.core")));
        try { UpdateRules.assetName("other.app"); throw new AssertionError(); }
        catch (IllegalArgumentException expected) { }
        String hash = "a".repeat(64);
        ok(UpdateRules.sha256("sha256:" + hash).equals(hash));
        for (String invalid : new String[]{"", "sha256:" + "X".repeat(64), "sha256:" + "0".repeat(63), "md5:" + hash}) {
            try { UpdateRules.sha256(invalid); throw new AssertionError(invalid); }
            catch (IllegalArgumentException expected) { }
        }
        String hashes = "b".repeat(64) + "  tinyasr-core-debug.apk\n"
                + "c".repeat(64) + "  tinyasr-full-debug.apk\n";
        ok(UpdateRules.checksumFor(hashes, "tinyasr-core-debug.apk")
                .equals("b".repeat(64)));
        ok(UpdateRules.checksumFor(hashes, "tinyasr-full-debug.apk")
                .equals("c".repeat(64)));
        try {
            UpdateRules.checksumFor(hashes, "unrelated.apk");
            throw new AssertionError("Should reject an absent APK");
        } catch (IllegalArgumentException expected) { }
        try {
            UpdateRules.checksumFor("xxx  tinyasr-full-debug.apk", "tinyasr-full-debug.apk");
            throw new AssertionError("Should reject malformed hash");
        } catch (IllegalArgumentException expected) { }
        ok(UpdateRules.newer(18,19));
        ok(!UpdateRules.newer(19,19));
        ok(!UpdateRules.newer(20,19));
        System.out.println("UpdateRules: 18 checks passed");
    }
}
