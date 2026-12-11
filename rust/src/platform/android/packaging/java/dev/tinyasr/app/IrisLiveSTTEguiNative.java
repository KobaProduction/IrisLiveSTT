package dev.tinyasr.app;

import java.lang.ref.WeakReference;

/** JNI binding for the optional Rust egui Activity; no ASR policy in Java. */
final class IrisLiveSTTEguiNative {
    private static volatile WeakReference<IrisLiveSTTEguiSurface> surface = new WeakReference<>(null);

    static native long create();
    static native void destroy(long handle);
    static native void surfaceReset(long handle);
    static native byte[] render(long handle, int width, int height, float density, long nowNanos);
    static native void touch(long handle, int action, int pointerId, float x, float y);
    static native void key(long handle, int code, boolean down, int meta);
    static native void text(long handle, String text);
    static native void paste(long handle, String text);
    static native void ime(long handle, int phase, String text);
    static native void deleteSurrounding(long handle, int before, int after);

    static void attach(IrisLiveSTTEguiSurface view) { surface = new WeakReference<>(view); }
    static void detach(IrisLiveSTTEguiSurface view) {
        if (surface.get() == view) surface = new WeakReference<>(null);
    }

    /** Called by Rust egui repaint callback, potentially from a native thread. */
    static void requestRender(long handle, long delayMillis) {
        IrisLiveSTTEguiSurface view = surface.get();
        if (view != null && view.handle() == handle) view.scheduleRender(delayMillis);
    }

    static void requestAnyRender() {
        IrisLiveSTTEguiSurface view = surface.get();
        if (view != null) view.scheduleRender(0);
    }

    private IrisLiveSTTEguiNative() {}
}
