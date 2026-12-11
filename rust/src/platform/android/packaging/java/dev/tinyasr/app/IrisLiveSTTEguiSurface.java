package dev.tinyasr.app;

import android.graphics.Color;
import android.opengl.GLSurfaceView;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.text.InputType;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;
import java.util.concurrent.atomic.AtomicBoolean;

/** Small Android OpenGL surface and touch/IME adapter for the shared Rust UI. */
final class IrisLiveSTTEguiSurface extends GLSurfaceView {
    private final RustSpeechActivity activity;
    private final long handle;
    private final Handler main = new Handler(Looper.getMainLooper());
    private final Object scheduleLock = new Object();
    private final Runnable repaint = this::drawScheduledFrame;
    private final AtomicBoolean imeWanted = new AtomicBoolean();
    private long scheduledAt = Long.MAX_VALUE;
    private volatile boolean active;
    private volatile boolean disposed;

    IrisLiveSTTEguiSurface(RustSpeechActivity activity, long handle) {
        super(activity);
        this.activity = activity;
        this.handle = handle;
        setFocusableInTouchMode(true);
        setEGLContextClientVersion(2);
        setPreserveEGLContextOnPause(true);
        setRenderer(new IrisLiveSTTEguiRenderer(this));
        setRenderMode(RENDERMODE_WHEN_DIRTY);
        setBackgroundColor(Color.BLACK);
    }

    long handle() { return handle; }

    void resumeDrawing() {
        active = true;
        super.onResume();
        scheduleRender(0);
    }

    void pauseDrawing() {
        synchronized (scheduleLock) {
            active = false;
            scheduledAt = Long.MAX_VALUE;
            main.removeCallbacks(repaint);
        }
        super.onPause();
        imeWanted.set(false);
    }

    void dispose() {
        pauseDrawing();
        disposed = true;
        IrisLiveSTTEguiNative.detach(this);
        IrisLiveSTTEguiNative.destroy(handle);
    }

    void scheduleRender(long delayMillis) {
        synchronized (scheduleLock) {
            if (!active || disposed) return;
            long now = SystemClock.uptimeMillis();
            long safe = Math.min(Math.max(0, delayMillis), Long.MAX_VALUE - now);
            long deadline = now + safe;
            if (deadline >= scheduledAt) return;
            main.removeCallbacks(repaint);
            scheduledAt = deadline;
            main.postAtTime(repaint, deadline);
        }
    }

    private void drawScheduledFrame() {
        synchronized (scheduleLock) {
            scheduledAt = Long.MAX_VALUE;
            if (!active || disposed) return;
        }
        requestRender();
    }

    void rendererFailed() {
        main.post(() -> {
            if (!disposed && !activity.isFinishing())
                activity.showFailure("Iris Live STT could not render the Rust interface");
        });
    }

    void publishOutput(int flags, String copied, String url, String unused) {
        boolean keyboard = (flags & 1) != 0;
        boolean paste = (flags & 2) != 0;
        boolean changed = imeWanted.getAndSet(keyboard) != keyboard;
        if (!changed && !paste && copied.isEmpty()) return;
        main.post(() -> {
            if (!active || disposed) return;
            if (changed) showKeyboard(keyboard);
            if (paste) activity.readClipboard(this::paste);
            if (!copied.isEmpty()) activity.copyToClipboard(copied);
        });
    }

    private void paste(String text) {
        submitInput(() -> IrisLiveSTTEguiNative.paste(handle, text));
    }

    private void showKeyboard(boolean show) {
        InputMethodManager manager = getContext().getSystemService(InputMethodManager.class);
        if (manager == null) return;
        if (show) {
            requestFocus();
            manager.showSoftInput(this, InputMethodManager.SHOW_IMPLICIT);
        } else {
            manager.hideSoftInputFromWindow(getWindowToken(), 0);
        }
    }

    private void submitInput(Runnable action) {
        if (disposed) return;
        queueEvent(() -> {
            if (!disposed) action.run();
        });
        scheduleRender(0);
    }

    @Override public boolean onTouchEvent(MotionEvent event) {
        int action = switch (event.getActionMasked()) {
            case MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN -> 0;
            case MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP -> 1;
            case MotionEvent.ACTION_MOVE -> 2;
            case MotionEvent.ACTION_CANCEL -> 3;
            default -> -1;
        };
        if (action < 0) return super.onTouchEvent(event);
        if (action == 0) requestFocus();
        boolean all = action == 2 || action == 3;
        int count = all ? event.getPointerCount() : 1;
        int[] ids = new int[count];
        float[] pos = new float[count * 2];
        for (int i = 0; i < count; i++) {
            int index = all ? i : event.getActionIndex();
            ids[i] = event.getPointerId(index);
            pos[i * 2] = event.getX(index);
            pos[i * 2 + 1] = event.getY(index);
        }
        submitInput(() -> {
            for (int i = 0; i < count; i++) {
                IrisLiveSTTEguiNative.touch(handle, action, ids[i], pos[i * 2], pos[i * 2 + 1]);
            }
        });
        if (event.getActionMasked() == MotionEvent.ACTION_UP) performClick();
        return true;
    }

    @Override public boolean performClick() {
        super.performClick();
        return true;
    }

    @Override public boolean onKeyDown(int code, KeyEvent event) {
        return forwardKey(event) || super.onKeyDown(code, event);
    }

    @Override public boolean onKeyUp(int code, KeyEvent event) {
        return forwardKey(event) || super.onKeyUp(code, event);
    }

    private boolean forwardKey(KeyEvent event) {
        int code = event.getKeyCode();
        if (code == KeyEvent.KEYCODE_BACK || code == KeyEvent.KEYCODE_VOLUME_UP
                || code == KeyEvent.KEYCODE_VOLUME_DOWN || code == KeyEvent.KEYCODE_VOLUME_MUTE)
            return false;
        boolean down = event.getAction() == KeyEvent.ACTION_DOWN;
        int meta = KeyEvent.normalizeMetaState(event.getMetaState());
        int unicode = event.getUnicodeChar(meta);
        boolean shortcut = event.isCtrlPressed() || event.isMetaPressed();
        submitInput(() -> {
            IrisLiveSTTEguiNative.key(handle, code, down, meta);
            if (down && !shortcut && Character.isValidCodePoint(unicode)
                    && !Character.isISOControl(unicode)) {
                IrisLiveSTTEguiNative.text(handle, new String(Character.toChars(unicode)));
            }
        });
        return true;
    }

    @Override public boolean onCheckIsTextEditor() { return true; }

    @Override public InputConnection onCreateInputConnection(EditorInfo editor) {
        editor.inputType = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_MULTI_LINE
                | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS;
        editor.imeOptions = EditorInfo.IME_FLAG_NO_EXTRACT_UI
                | EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING;
        editor.initialSelStart = editor.initialSelEnd = -1;
        return new EguiInputConnection();
    }

    private final class EguiInputConnection extends BaseInputConnection {
        private String composing = "";
        EguiInputConnection() { super(IrisLiveSTTEguiSurface.this, true); }

        @Override public boolean setComposingText(CharSequence text, int cursor) {
            composing = text.toString();
            sendIme(1, composing);
            return true;
        }

        @Override public boolean commitText(CharSequence text, int cursor) {
            composing = "";
            sendIme(2, text.toString());
            return true;
        }

        @Override public boolean finishComposingText() {
            if (!composing.isEmpty()) commitText(composing, 1);
            return true;
        }

        @Override public void closeConnection() {
            composing = "";
            sendIme(3, "");
            super.closeConnection();
        }

        @Override public boolean deleteSurroundingText(int before, int after) {
            return deleteSurroundingTextInCodePoints(before, after);
        }

        @Override public boolean deleteSurroundingTextInCodePoints(int before, int after) {
            if (before < 0 || after < 0) return false;
            submitInput(() -> IrisLiveSTTEguiNative.deleteSurrounding(handle, before, after));
            return true;
        }

        @Override public boolean sendKeyEvent(KeyEvent event) {
            return forwardKey(event);
        }

        private void sendIme(int phase, String text) {
            submitInput(() -> IrisLiveSTTEguiNative.ime(handle, phase, text));
        }
    }
}
