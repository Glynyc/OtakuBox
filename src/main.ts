import { mount } from "svelte";
import "./styles/theme.css";
import App from "./App.svelte";
import { api } from "./lib/api";

// Dev only: the Tauri window has no reload shortcut of its own. F5 / Ctrl+R / Ctrl+Shift+R
// reload the page (the dev server sends no-store, so a reload always refetches everything).
if (import.meta.env.DEV) {
  window.addEventListener(
    "keydown",
    (e) => {
      if (e.key === "F5" || ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === "r")) {
        e.preventDefault();
        location.reload();
      }
    },
    { capture: true },
  );
}

mount(App, { target: document.getElementById("app")! });
// The window starts hidden (no white flash): show it now that the app's DOM and theme CSS
// exist, so its first paint is the UI. Not requestAnimationFrame: hidden pages get no
// animation frames, so it would only fire after the backend's fallback timeout.
setTimeout(() => {
  api.appReady().catch(() => {});
}, 0);
