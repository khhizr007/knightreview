import type { CapacitorConfig } from "@capacitor/cli";

// The Android app wraps the app build (`npm run build:app`, into dist-app): the phone interface,
// talking to the public KnightReview server.
const config: CapacitorConfig = {
  appId: "com.devianlabs.knightreview",
  appName: "KnightReview",
  webDir: "dist-app",
  backgroundColor: "#302e2b",
  android: {
    // Phones the WebView engine (WASM, workers) runs well on: Android 7 and newer.
    minWebViewVersion: 80,
  },
  plugins: {
    // Requests to Chess.com, Lichess and the KnightReview server go through the phone's own HTTP
    // stack, so they need no CORS headers from those servers.
    CapacitorHttp: { enabled: true },
    // Light status bar icons over the app's dark top bar; the page pads itself with the insets.
    SystemBars: { style: "DARK", insetsHandling: "css" },
  },
};

export default config;
