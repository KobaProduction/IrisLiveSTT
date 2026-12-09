package dev.tinyasr.app;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.view.View;

/** Lightweight time-domain microphone meter; no FFT or microphone buffer copy. */
public final class VoiceLevelView extends View {
    private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final int activeColor;
    private final int idleColor;
    private float level;
    private float displayed;
    private boolean listening;

    public VoiceLevelView(Context context, int activeColor, int idleColor) {
        super(context);
        this.activeColor = activeColor;
        this.idleColor = idleColor;
        setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
    }

    /** Values already normalized to 0..1 by MicCapture; called on UI thread. */
    public void setLevel(float value) {
        level = Math.max(0f, Math.min(1f, value));
        invalidate();
    }

    public void setListening(boolean value) {
        listening = value;
        if (!value) level = 0f;
        invalidate();
    }

    @Override protected void onDraw(Canvas canvas) {
        super.onDraw(canvas);
        displayed += (level - displayed) * 0.42f;
        float dp = getResources().getDisplayMetrics().density;
        float width = getWidth(), height = getHeight();
        int bars = 27;
        float spacing = width / bars;
        float barWidth = Math.min(4.5f * dp, spacing * 0.45f);
        float baseline = height / 2f;
        for (int i = 0; i < bars; i++) {
            float shape = (float) Math.abs(Math.sin(i * 0.58 + 0.3));
            float barHeight = (2.5f + displayed * (height / dp - 8f) * (0.25f + 0.75f * shape)) * dp;
            barHeight = Math.min(height - 2f * dp, barHeight);
            float x = spacing * (i + 0.5f);
            paint.setColor(listening ? activeColor : idleColor);
            paint.setAlpha(listening ? 245 : 95);
            canvas.drawRoundRect(x - barWidth/2, baseline - barHeight/2,
                    x + barWidth/2, baseline + barHeight/2,
                    barWidth / 2, barWidth / 2, paint);
        }
        if (listening && Math.abs(level - displayed) > 0.012f) postInvalidateDelayed(75);
    }
}
