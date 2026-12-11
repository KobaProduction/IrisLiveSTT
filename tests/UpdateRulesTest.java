package dev.tinyasr.app;

public final class UpdateRulesTest {
    private static int checked;
    private static void ok(boolean b, String reason) {
        if (!b) throw new AssertionError(reason);
        checked++;
    }
    private static void rejects(Runnable action) {
        boolean failed = false;
        try { action.run(); } catch (IllegalArgumentException expected) { failed = true; }
        ok(failed, "expected argument rejection");
    }
    public static void main(String[] args) {
        ok(UpdateRules.validVersion("1.1.1"), "base version");
        ok(UpdateRules.validVersion("2099.999.999"), "maximum base");
        for (String invalid : new String[]{"v1.1.1", "1.1.1.1", "01.1.1", "2.02", "2100.0", "", "2.-1"}) {
            ok(!UpdateRules.validVersion(invalid), "invalid version " + invalid);
        }
        ok(UpdateRules.releaseTag("v1.1.1", "stable", "1.1.1"), "stable tag");
        ok(UpdateRules.releaseTag("nightly", "nightly", "1.1.1"), "nightly tag");
        ok(!UpdateRules.releaseTag("koba-v2.2-voice-preview.9", "nightly", "2.2"), "legacy tags excluded");
        ok(!UpdateRules.releaseTag("nightly", "stable", "1.1.1"), "cross-channel tag excluded");
        ok(UpdateRules.validCommit("a".repeat(40)), "Git SHA");
        ok(!UpdateRules.validCommit("z".repeat(40)), "invalid SHA");
        ok(UpdateRules.versionCode("nightly", 17) == 1034, "nightly code");
        ok(UpdateRules.versionCode("stable", 17) == 1035, "stable code");
        rejects(() -> UpdateRules.versionCode("nightly", 0));
        rejects(() -> UpdateRules.versionCode("nightly", Integer.MAX_VALUE));
        ok(UpdateRules.validIdentity("stable", "1.1.1", 45, 0, "b".repeat(40)), "stable identity");
        ok(UpdateRules.validIdentity("nightly", "1.1.1", 45, 3, "b".repeat(40)), "nightly identity");
        ok(!UpdateRules.validIdentity("stable", "1.1.1", 45, 3, "b".repeat(40)), "stable no revision");
        ok(!UpdateRules.validIdentity("nightly", "1.1.1", 45, 0, "b".repeat(40)), "nightly revision required");
        ok("dev.tinyasr.app".equals(UpdateRules.packageName("stable", false)), "stable full package");
        ok("dev.tinyasr.app.core".equals(UpdateRules.packageName("stable", true)), "stable core package");
        ok("dev.tinyasr.app.nightly".equals(UpdateRules.packageName("nightly", false)), "nightly full package");
        ok("dev.tinyasr.app.nightly.core".equals(UpdateRules.packageName("nightly", true)), "nightly core package");
        ok("IrisLiveSTT-1.1.1-android.apk".equals(UpdateRules.assetName("stable", "1.1.1", 0, "dev.tinyasr.app")), "stable asset");
        ok("IrisLiveSTT-nightly-1.1.1.3-android-core.apk".equals(UpdateRules.assetName("nightly", "1.1.1", 3, "dev.tinyasr.app.nightly.core")), "nightly asset");
        rejects(() -> UpdateRules.assetName("nightly", "1.1.1", 3, "dev.tinyasr.app"));
        ok("IrisLiveSTT-1.1.1-windows-x64-setup.exe".equals(
                UpdateRules.windowsAssetName("stable", "1.1.1", 0)), "stable Windows Setup");
        ok("IrisLiveSTT-nightly-1.1.1.3-windows-x64-setup.exe".equals(
                UpdateRules.windowsAssetName("nightly", "1.1.1", 3)), "nightly Windows Setup");
        rejects(() -> UpdateRules.windowsAssetName("stable", "1.1.1", 3));
        rejects(() -> UpdateRules.windowsAssetName("nightly", "1.1.1", 0));
        ok(UpdateRules.newer("nightly", "1.1.1", 44, 1088, false, "nightly", "1.1.1", 45, 1090), "new nightly");
        ok(!UpdateRules.newer("nightly", "1.1.1", 45, 1090, false, "nightly", "1.1.1", 45, 1090), "no same nightly");
        ok(!UpdateRules.newer("stable", "1.1.1", 44, 1089, false, "nightly", "1.1.1", 45, 1090), "no cross-channel");
        ok(UpdateRules.newer("stable", "1.1.1", 44, 1089, false, "stable", "1.1.2", 46, 1093), "new stable");
        ok(!UpdateRules.newer("stable", "1.1.1", 44, 1089, false, "stable", "1.1.1", 46, 1093), "same stable excluded");
        ok(UpdateRules.legacyBridgeTag("koba-v2.2-voice-preview.10"), "first legacy bridge tag");
        ok(UpdateRules.legacyBridgeTag("koba-v2.2-voice-preview.23"), "later legacy bridge tag");
        ok(!UpdateRules.legacyBridgeTag("koba-v2.2-voice-preview.9"), "preview 9 not a bridge");
        ok(!UpdateRules.legacyBridgeTag("v1.1.1"), "stable not a bridge");
        ok(!UpdateRules.legacyBridgeTag("nightly"), "nightly not a bridge");
        ok(UpdateRules.newer("stable", "1.1.1", 45, 1091, true,
                "stable", "1.1.1", 46, 1093), "same-base bridge can upgrade to first Stable");
        ok(!UpdateRules.newer("stable", "1.1.1", 45, 1091, false,
                "stable", "1.1.1", 46, 1093), "ordinary Stable cannot be replaced");
        ok(!UpdateRules.newer("stable", "1.1.1", 45, 1091, true,
                "stable", "1.1.1", 45, 1091), "bridge cannot reinstall itself");
        ok(!UpdateRules.newer("stable", "1.1.1", 45, 1091, true,
                "nightly", "1.1.1", 46, 1092), "bridge cannot switch channels");
        ok(!UpdateRules.newer("stable", "1.1.1", 45, 1091, true,
                "stable", "1.1.0", 46, 1093), "bridge cannot downgrade base version");
        ok(UpdateRules.sha256("sha256:" + "a".repeat(64)).equals("a".repeat(64)), "hash");
        rejects(() -> UpdateRules.sha256("sha256:" + "A".repeat(64)));
        System.out.println("UpdateRules: " + checked + " checks passed");
    }
}
