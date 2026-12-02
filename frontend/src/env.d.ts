/// <reference types="vite/client" />

interface ImportMetaEnv {
  /** The API's origin for the Android app build (`.env.app`); unset on the website, which is same-origin. */
  readonly VITE_API_BASE?: string;
  /** "mobile" in the Android app build: the app opens the mobile interface only. */
  readonly VITE_UI?: string;
}

interface ImportMeta {
  readonly env: ImportMetaEnv;
}
