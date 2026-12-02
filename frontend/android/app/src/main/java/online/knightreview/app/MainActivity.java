package online.knightreview.app;

import android.os.Bundle;
import com.getcapacitor.BridgeActivity;

public class MainActivity extends BridgeActivity {

    @Override
    public void onCreate(Bundle savedInstanceState) {
        // App plugins register before the bridge starts.
        registerPlugin(HapticsPlugin.class);
        super.onCreate(savedInstanceState);
    }
}
