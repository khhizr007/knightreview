// Where the app runs: inside the Android app (Capacitor) or in a browser.
import { Capacitor } from "@capacitor/core";

/** True inside the Android (or a future iOS) app, false on the website. */
export const isNative: boolean = Capacitor.isNativePlatform();

/** "android", "ios" or "web". */
export const platform: string = Capacitor.getPlatform();
