package com.devianlabs.knightreview.offline;

/**
 * The review server built into the app (libreview_mobile.so, backend/crates/review-mobile): the
 * server's own code and Stockfish 18, answering the API in-process.
 *
 * <p>The library loads on first use. Every method may block for a moment; call them off the main
 * thread.
 */
final class NativeReviews {

    private static boolean loaded;
    private static String loadError;

    private NativeReviews() {}

    /** Loads the library once; returns null, or why it could not load. */
    static synchronized String load() {
        if (loaded) return null;
        if (loadError != null) return loadError;
        try {
            System.loadLibrary("review_mobile");
            loaded = true;
            return null;
        } catch (Throwable t) {
            loadError = "The review engine is not in this build: " + t.getMessage();
            return loadError;
        }
    }

    /**
     * Starts the service with {@code engines} engines, keeping finished reviews in {@code storeDir}.
     * Each network is {@code length} bytes at {@code offset} in the open file {@code fd} (the APK),
     * mapped in place. Returns null, or why it could not start. Starting again does nothing.
     */
    static native String start(String storeDir, int engines, int bigFd, long bigOffset, long bigLength,
                               int smallFd, long smallOffset, long smallLength);

    /** One API request, as the server takes it; returns the status, a line break, and the body. */
    static native String request(String method, String path, String body);

    /** Stops the engines that are not searching, to give their memory back; returns how many. */
    static native int releaseIdle();

    /** What the service runs, as JSON, or null before it starts. */
    static native String info();
}
