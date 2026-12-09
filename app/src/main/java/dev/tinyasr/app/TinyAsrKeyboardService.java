package dev.tinyasr.app;

/** Default-capable voice-only keyboard. No text keys or secondary editor;
 * Stop finalizes into the active field and keeps this IME selected. */
public final class TinyAsrKeyboardService extends TinyAsrVoiceInputService {
    @Override protected boolean returnOnStop() { return false; }
}
