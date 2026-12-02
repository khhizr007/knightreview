import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import "./styles.css";

const root = document.getElementById("root");
if (!root) throw new Error("missing #root element");

// The Android app build opens the phone interface only; on the website it can be previewed with
// ?ui=mobile. It loads as its own chunk, so the website's page does not grow.
const mobile = import.meta.env.VITE_UI === "mobile" || new URLSearchParams(window.location.search).get("ui") === "mobile";

if (mobile) {
  void import("./mobile/MobileApp").then(({ MobileApp }) =>
    createRoot(root).render(
      <StrictMode>
        <MobileApp />
      </StrictMode>,
    ),
  );
} else {
  createRoot(root).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
}
