package com.devianlabs.knightreview;

import android.content.Context;
import android.media.AudioAttributes;
import android.os.Build;
import android.os.VibrationAttributes;
import android.os.VibrationEffect;
import android.os.VibrationEffect.Composition;
import android.os.Vibrator;
import android.os.VibratorManager;
import com.getcapacitor.JSArray;
import com.getcapacitor.JSObject;
import com.getcapacitor.Plugin;
import com.getcapacitor.PluginCall;
import com.getcapacitor.PluginMethod;
import com.getcapacitor.annotation.CapacitorPlugin;
import org.json.JSONObject;

/**
 * Plays the app's haptic patterns (src/platform/haptics.ts).
 *
 * <p>A pattern is a list of VibrationEffect.Composition primitives played back to back. It plays
 * only where the phone supports every primitive the app uses ("rich", Android 12 and newer with a
 * capable motor). Other phones with a vibrator get one predefined effect for the main events
 * ("basic", Android 10 and newer), tuned by the phone maker; older ones get nothing. Effects are
 * marked as touch feedback, so the system's "Touch feedback" switch turns them off too.
 */
@CapacitorPlugin(name = "KrHaptics")
public class HapticsPlugin extends Plugin {

    private Vibrator vibrator;
    private String level = "none";

    @Override
    public void load() {
        Context context = getContext();
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            VibratorManager manager = (VibratorManager) context.getSystemService(Context.VIBRATOR_MANAGER_SERVICE);
            vibrator = manager != null ? manager.getDefaultVibrator() : null;
        } else {
            vibrator = (Vibrator) context.getSystemService(Context.VIBRATOR_SERVICE);
        }
        if (vibrator == null || !vibrator.hasVibrator()) {
            level = "none";
        } else if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && vibrator.areAllPrimitivesSupported(
            Composition.PRIMITIVE_CLICK, Composition.PRIMITIVE_THUD, Composition.PRIMITIVE_SPIN,
            Composition.PRIMITIVE_QUICK_RISE, Composition.PRIMITIVE_SLOW_RISE, Composition.PRIMITIVE_QUICK_FALL,
            Composition.PRIMITIVE_TICK, Composition.PRIMITIVE_LOW_TICK)) {
            level = "rich";
        } else if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            level = "basic";
        } else {
            level = "none";
        }
    }

    @PluginMethod
    public void support(PluginCall call) {
        JSObject out = new JSObject();
        out.put("level", level);
        call.resolve(out);
    }

    @PluginMethod
    public void play(PluginCall call) {
        try {
            VibrationEffect effect = null;
            if ("rich".equals(level) && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                effect = composition(call.getArray("primitives"));
            } else if ("basic".equals(level) && Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                int fallback = call.getInt("fallback", -1);
                if (fallback >= 0) effect = VibrationEffect.createPredefined(fallback);
            }
            if (effect != null) vibrate(effect);
            call.resolve();
        } catch (Exception e) {
            // A haptic that cannot play is not an error the page needs to handle.
            call.resolve();
        }
    }

    private VibrationEffect composition(JSArray primitives) throws Exception {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S || primitives == null || primitives.length() == 0) return null;
        VibrationEffect.Composition composition = VibrationEffect.startComposition();
        for (int i = 0; i < primitives.length(); i++) {
            JSONObject p = primitives.getJSONObject(i);
            float scale = (float) Math.max(0, Math.min(1, p.getDouble("s")));
            composition.addPrimitive(p.getInt("t"), scale, p.optInt("d", 0));
        }
        return composition.compose();
    }

    private void vibrate(VibrationEffect effect) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q || vibrator == null) return;
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            vibrator.vibrate(effect, VibrationAttributes.createForUsage(VibrationAttributes.USAGE_TOUCH));
        } else {
            AudioAttributes attributes = new AudioAttributes.Builder()
                .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                .setUsage(AudioAttributes.USAGE_ASSISTANCE_SONIFICATION)
                .build();
            vibrator.vibrate(effect, attributes);
        }
    }
}
