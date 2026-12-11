package dev.tinyasr.app;

public final class UpdateRulesTest {
    private static int checked;
    private static void ok(boolean value, String reason) {
        if (!value) throw new AssertionError(reason);
        checked++;
    }
    private static void rejects(Runnable action) {
        boolean failed = false;
        try { action.run(); } catch (IllegalArgumentException expected) { failed = true; }
        ok(failed, "Expected invalid version or package");
    }
    public static void main(String[] args) {
        ok(UpdateRules.validVersion("0.1.1"), "first release");
        ok(UpdateRules.validVersion("0.1.2"), "second release");
        for (String invalid : new String[] {
                "0.1", "0.1.0", "0.1.1.1", "00.1.1", "0.01.1",
                "0.1.01", "v0.1.1", "", "2.2" }) {
            ok(!UpdateRules.validVersion(invalid), "invalid version " + invalid);
        }
        ok(UpdateRules.revision("0.1.1") == 1, "first build number");
        ok(UpdateRules.revision("0.1.2") == 2, "second build number");
        ok(UpdateRules.versionOrder("0.1.2") > UpdateRules.versionOrder("0.1.1"), "ordered");
        ok(UpdateRules.releaseTag("v0.1.1", "stable", "0.1.1"), "stable tag");
        ok(UpdateRules.releaseTag("nightly", "nightly", "0.1.1"), "rolling nightly");
        ok(!UpdateRules.releaseTag("nightly", "stable", "0.1.1"), "cross channel rejected");
        ok(UpdateRules.validCommit("a".repeat(40)), "full commit");
        ok(!UpdateRules.validCommit("z".repeat(40)), "bad commit");
        ok(UpdateRules.versionCode("nightly", 1) == 2, "reset Nightly versionCode");
        ok(UpdateRules.versionCode("stable", 1) == 3, "reset Stable versionCode");
        ok(UpdateRules.versionCode("nightly", 2) == 4, "next Nightly versionCode");
        rejects(() -> UpdateRules.versionCode("nightly", 0));
        rejects(() -> UpdateRules.versionCode("nightly", Integer.MAX_VALUE));
        ok(UpdateRules.validIdentity("stable", "0.1.1", 1, 0, "b".repeat(40)), "stable identity");
        ok(UpdateRules.validIdentity("nightly", "0.1.1", 1, 1, "b".repeat(40)), "nightly identity");
        ok(!UpdateRules.validIdentity("nightly", "0.1.1", 1, 2, "b".repeat(40)), "no extra revision");
        ok(!UpdateRules.validIdentity("stable", "0.1.1", 1, 1, "b".repeat(40)), "stable no nightly revision");
        ok(!UpdateRules.validIdentity("nightly", "0.1.1", 2, 2, "b".repeat(40)), "sequence matches patch");
        ok("dev.tinyasr.app".equals(UpdateRules.packageName("stable", false)), "stable full");
        ok("dev.tinyasr.app.core".equals(UpdateRules.packageName("stable", true)), "stable core");
        ok("dev.tinyasr.app.nightly".equals(UpdateRules.packageName("nightly", false)), "nightly full");
        ok("dev.tinyasr.app.nightly.core".equals(UpdateRules.packageName("nightly", true)), "nightly core");
        ok("IrisLiveSTT-0.1.1-android.apk".equals(
                UpdateRules.assetName("stable", "0.1.1", 0, "dev.tinyasr.app")), "stable APK");
        ok("IrisLiveSTT-nightly-0.1.1-android-core.apk".equals(
                UpdateRules.assetName("nightly", "0.1.1", 1, "dev.tinyasr.app.nightly.core")), "Nightly APK");
        ok("IrisLiveSTT-0.1.1-windows-x64-setup.exe".equals(
                UpdateRules.windowsAssetName("stable", "0.1.1", 0)), "stable Setup");
        ok("IrisLiveSTT-nightly-0.1.1-windows-x64-setup.exe".equals(
                UpdateRules.windowsAssetName("nightly", "0.1.1", 1)), "nightly Setup");
        rejects(() -> UpdateRules.assetName("nightly", "0.1.1", 0, "dev.tinyasr.app.nightly"));
        rejects(() -> UpdateRules.windowsAssetName("stable", "0.1.1", 1));
        ok(UpdateRules.newer("nightly", "0.1.1", 1, 2,
                "nightly", "0.1.2", 2, 4), "new Nightly");
        ok(UpdateRules.newer("stable", "0.1.1", 1, 3,
                "stable", "0.1.2", 2, 5), "new Stable");
        ok(!UpdateRules.newer("stable", "0.1.1", 1, 3,
                "stable", "0.1.1", 1, 3), "stable immutable");
        ok(!UpdateRules.newer("nightly", "0.1.1", 1, 2,
                "stable", "0.1.2", 2, 5), "cross channel forbidden");
        ok(UpdateRules.sha256("sha256:" + "a".repeat(64)).equals("a".repeat(64)), "digest");
        rejects(() -> UpdateRules.sha256("sha256:" + "A".repeat(64)));
        System.out.println("UpdateRules: " + checked + " checks passed");
    }
}
