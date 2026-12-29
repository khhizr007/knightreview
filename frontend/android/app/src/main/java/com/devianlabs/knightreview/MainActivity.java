package com.devianlabs.knightreview;

import android.os.Bundle;
import androidx.core.splashscreen.SplashScreen;
import com.devianlabs.knightreview.offline.OfflineReviewPlugin;
import com.getcapacitor.BridgeActivity;

public class MainActivity extends BridgeActivity {

    @Override
    public void onCreate(Bundle savedInstanceState) {
        SplashScreen.installSplashScreen(this).setOnExitAnimationListener(view -> view.remove());
        // App plugins register before the bridge starts.
        registerPlugin(HapticsPlugin.class);
        registerPlugin(OfflineReviewPlugin.class);
        super.onCreate(savedInstanceState);
    }
}
