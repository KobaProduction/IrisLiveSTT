package android.os;
public final class Handler {
    public Handler(Looper looper) {}
    public void post(Runnable runnable) { runnable.run(); }
}
