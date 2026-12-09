package online.knightreview.app;

import android.os.Bundle;
import android.os.SystemClock;
import androidx.core.splashscreen.SplashScreen;
import com.getcapacitor.BridgeActivity;

public class MainActivity extends BridgeActivity {

    /** Longest the launch screen waits for the page, so a slow start never hangs on it. */
    private static final long MAX_SPLASH_MS = 3000;

    @Override
    public void onCreate(Bundle savedInstanceState) {
        // The launch screen stays until the page has drawn the same logo (LaunchPlugin), then goes
        // at once: the page animates the logo from there.
        SplashScreen splash = SplashScreen.installSplashScreen(this);
        long start = SystemClock.uptimeMillis();
        LaunchPlugin.ready = false;
        splash.setKeepOnScreenCondition(() -> !LaunchPlugin.ready && SystemClock.uptimeMillis() - start < MAX_SPLASH_MS);
        splash.setOnExitAnimationListener(view -> view.remove());
        // App plugins register before the bridge starts.
        registerPlugin(HapticsPlugin.class);
        registerPlugin(LaunchPlugin.class);
        super.onCreate(savedInstanceState);
    }
}
