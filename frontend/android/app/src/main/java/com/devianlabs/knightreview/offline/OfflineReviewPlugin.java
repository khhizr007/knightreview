package com.devianlabs.knightreview.offline;

import android.app.ActivityManager;
import android.content.ComponentCallbacks2;
import android.content.Context;
import android.content.res.AssetFileDescriptor;
import android.content.res.Configuration;
import android.view.WindowManager;
import com.getcapacitor.JSObject;
import com.getcapacitor.Plugin;
import com.getcapacitor.PluginCall;
import com.getcapacitor.PluginMethod;
import com.getcapacitor.annotation.CapacitorPlugin;
import java.io.File;
import java.io.IOException;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import org.json.JSONObject;

/**
 * Reviews on the phone (src/api/local.ts): the review server built into the app answers the
 * same API requests the app sends knightreview.online.
 *
 * <p>The engine's networks are uncompressed assets (stockfish/*.nnue, added by build.gradle), mapped
 * in place from the APK. The number of engines that search at once follows the phone's memory and
 * cores ({@link #enginesFor}); it changes how fast a review runs, never what it finds.
 */
@CapacitorPlugin(name = "KrOfflineReview")
public class OfflineReviewPlugin extends Plugin {

    /** Stockfish 18's networks (embedded-stockfish BIG_NETWORK and SMALL_NETWORK). */
    static final String BIG_NETWORK = "stockfish/nn-c288c895ea92.nnue";
    static final String SMALL_NETWORK = "stockfish/nn-37f18f62d772.nnue";

    /** Below this much memory (as Android reports it) reviews stay on the server. */
    static final long MIN_MEMORY_MB = 2_600;

    // Two threads: a long request (a review's result) does not hold up a progress poll.
    private final ExecutorService executor = Executors.newFixedThreadPool(2);
    private int engines;
    private long memoryMb;
    private String unavailable;
    private volatile boolean started;
    private volatile String startError;

    @Override
    public void load() {
        Context context = getContext();
        ActivityManager am = (ActivityManager) context.getSystemService(Context.ACTIVITY_SERVICE);
        ActivityManager.MemoryInfo memory = new ActivityManager.MemoryInfo();
        boolean lowRam = false;
        if (am != null) {
            am.getMemoryInfo(memory);
            lowRam = am.isLowRamDevice();
        }
        memoryMb = memory.totalMem / (1024 * 1024);
        engines = enginesFor(memoryMb, Runtime.getRuntime().availableProcessors(), lowRam);
        if (engines == 0) {
            unavailable = "This phone has too little memory to review games on its own.";
        } else if (!hasNetwork(context, BIG_NETWORK) || !hasNetwork(context, SMALL_NETWORK)) {
            unavailable = "The engine's files are missing from this build.";
        }
        context.registerComponentCallbacks(new ComponentCallbacks2() {
            @Override
            public void onTrimMemory(int level) {
                // The app is in the background or the phone is short of memory: give the idle
                // engines' memory back (a running review keeps its engines).
                if (level >= TRIM_MEMORY_UI_HIDDEN) releaseIdle();
            }

            @Override
            public void onConfigurationChanged(Configuration configuration) {}

            @Override
            public void onLowMemory() {
                releaseIdle();
            }
        });
    }

    /**
     * Engines that search at once. Each holds about 200 MB while started (its copy of the
     * networks' weights and its 64 MB hash; the networks' 112 MB file is mapped once for all), so
     * the count follows the memory; it never exceeds half the cores, since a phone's other half
     * are its slower efficiency cores.
     */
    static int enginesFor(long memoryMb, int cores, boolean lowRam) {
        if (lowRam || memoryMb < MIN_MEMORY_MB) return 0;
        int byMemory = memoryMb >= 6_800 ? 3 : memoryMb >= 4_800 ? 2 : 1;
        int byCores = Math.max(1, cores / 2);
        return Math.min(byMemory, byCores);
    }

    private static boolean hasNetwork(Context context, String asset) {
        // openFd works only for an asset stored uncompressed, which is what the engine maps.
        try (AssetFileDescriptor fd = context.getAssets().openFd(asset)) {
            return fd.getLength() > 0;
        } catch (IOException e) {
            return false;
        }
    }

    /** Starts the built-in server once; returns null, or why it cannot run. */
    private synchronized String ensureStarted() {
        if (unavailable != null) return unavailable;
        if (started) return null;
        if (startError != null) return startError;
        String error = NativeReviews.load();
        if (error == null) {
            File store = new File(getContext().getCacheDir(), "reviews");
            //noinspection ResultOfMethodCallIgnored
            store.mkdirs();
            try (AssetFileDescriptor big = getContext().getAssets().openFd(BIG_NETWORK);
                 AssetFileDescriptor small = getContext().getAssets().openFd(SMALL_NETWORK)) {
                error = NativeReviews.start(store.getAbsolutePath(), engines,
                    big.getParcelFileDescriptor().getFd(), big.getStartOffset(), big.getLength(),
                    small.getParcelFileDescriptor().getFd(), small.getStartOffset(), small.getLength());
            } catch (IOException e) {
                error = "The engine's files could not be opened: " + e.getMessage();
            }
        }
        if (error == null) started = true;
        else startError = error;
        return error;
    }

    private void releaseIdle() {
        if (!started || executor.isShutdown()) return;
        try {
            executor.execute(NativeReviews::releaseIdle);
        } catch (java.util.concurrent.RejectedExecutionException e) {
            // The app is closing.
        }
    }

    /**
     * Whether reviews can run on this phone, and with how many engines. Loads the library (a
     * build without it says so here, not at the first review) but starts no engine.
     */
    @PluginMethod
    public void status(PluginCall call) {
        if (unavailable == null && startError == null) {
            String error = NativeReviews.load();
            if (error != null) startError = error;
        }
        JSObject out = new JSObject();
        out.put("available", unavailable == null && startError == null);
        if (unavailable != null || startError != null) {
            out.put("reason", unavailable != null ? unavailable : startError);
        }
        out.put("engines", engines);
        out.put("memoryMb", memoryMb);
        call.resolve(out);
    }

    /** An API request: { method, path, body? } to { status, body }, as the server answers it. */
    @PluginMethod
    public void request(PluginCall call) {
        String method = call.getString("method", "GET");
        String path = call.getString("path", "/");
        String body = call.getString("body");
        executor.execute(() -> {
            try {
                String error = ensureStarted();
                if (error != null) {
                    call.reject(error, "unavailable");
                    return;
                }
                String raw = NativeReviews.request(method, path, body);
                int split = raw.indexOf('\n');
                JSObject out = new JSObject();
                out.put("status", Integer.parseInt(raw.substring(0, split)));
                out.put("body", raw.substring(split + 1));
                call.resolve(out);
            } catch (Throwable t) {
                call.reject("The review engine failed: " + t.getMessage(), "failed");
            }
        });
    }

    /** What the built-in server runs (engine, Stockfish build, engines), once it has started. */
    @PluginMethod
    public void info(PluginCall call) {
        executor.execute(() -> {
            JSObject out = new JSObject();
            try {
                String info = started ? NativeReviews.info() : null;
                if (info != null) out = JSObject.fromJSONObject(new JSONObject(info));
            } catch (Exception e) {
                // Nothing to report.
            }
            out.put("engines", engines);
            call.resolve(out);
        });
    }

    /** Keeps the screen on while a review runs on the phone, so the phone does not pause it. */
    @PluginMethod
    public void keepAwake(PluginCall call) {
        boolean on = Boolean.TRUE.equals(call.getBoolean("on", false));
        getBridge().executeOnMainThread(() -> {
            if (getActivity() != null) {
                if (on) getActivity().getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
                else getActivity().getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            }
            call.resolve();
        });
    }

    @Override
    protected void handleOnStop() {
        super.handleOnStop();
        releaseIdle();
    }

    @Override
    protected void handleOnDestroy() {
        executor.shutdown();
        super.handleOnDestroy();
    }
}
