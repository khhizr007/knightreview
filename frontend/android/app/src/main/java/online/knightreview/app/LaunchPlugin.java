package online.knightreview.app;

import com.getcapacitor.Plugin;
import com.getcapacitor.PluginCall;
import com.getcapacitor.PluginMethod;
import com.getcapacitor.annotation.CapacitorPlugin;

/**
 * The page says when it has drawn its launch screen (src/mobile/Launch.tsx), so the system launch
 * screen can go without a blank frame between the two.
 */
@CapacitorPlugin(name = "KrLaunch")
public class LaunchPlugin extends Plugin {

    /** Set once the page has drawn; read by MainActivity's splash screen condition. */
    static volatile boolean ready = false;

    @PluginMethod
    public void ready(PluginCall call) {
        ready = true;
        call.resolve();
    }
}
