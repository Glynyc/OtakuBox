import { defineConfig, type Plugin } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

const host = process.env.TAURI_DEV_HOST;

/** A request for a component's emitted-CSS module (`X.svelte?svelte&type=style&lang.css`). */
export const STYLE_MODULE_RE = /\.svelte\?(?:[^#]*&)?svelte&type=style/;

/**
 * Dev server only, for the webview's sake (carried over from Choumai):
 * - Every response is `Cache-Control: no-store`. Vite sends `no-cache` (revalidate), but
 *   WebKitGTK's network cache also remembers each page's subresources and re-requests them
 *   speculatively on the next load, even ones the new code no longer imports.
 * - Style-module requests are never handed to Vite (it would read the raw .svelte file as
 *   CSS). Each one is logged and answered with 404.
 */
const devGuard: Plugin = {
  name: "otakubox-dev-guard",
  apply: "serve",
  configureServer(server) {
    server.middlewares.use((req, res, next) => {
      const setHeader = res.setHeader.bind(res);
      res.setHeader = (name, value) =>
        setHeader(name, name.toLowerCase() === "cache-control" ? "no-store" : value);
      const writeHead = res.writeHead.bind(res) as (...a: unknown[]) => typeof res;
      res.writeHead = ((...args: unknown[]) => {
        for (const a of args)
          if (a && typeof a === "object" && !Array.isArray(a))
            for (const k of Object.keys(a)) if (k.toLowerCase() === "cache-control") delete (a as Record<string, unknown>)[k];
        setHeader("Cache-Control", "no-store");
        return writeHead(...args);
      }) as typeof res.writeHead;
      setHeader("Cache-Control", "no-store");

      if (req.url && STYLE_MODULE_RE.test(req.url)) {
        server.config.logger.warn(
          `[otakubox] Ignored a request for an emitted-CSS module, which dev never serves: ${req.url} ` +
            `(referer ${req.headers.referer ?? "none"}). Components inject their own CSS in dev, so this is a stale request; the page is unaffected.`,
          { timestamp: true },
        );
        res.statusCode = 404;
        res.setHeader("Content-Type", "text/plain");
        res.end("Component CSS is injected by the component's JS in dev.");
        return;
      }
      next();
    });
  },
};

/**
 * Every bare import in src/ (checked by src/lib/deps.test.ts). Pre-bundled when the dev
 * server starts, so Vite never discovers a dependency mid-session and force-reloads the page.
 */
export const APP_DEPS = [
  "svelte",
  "svelte/reactivity",
  "svelte/transition",
  "@tauri-apps/api/core",
  "@tauri-apps/api/event",
];

// Tauri expects a fixed port and shouldn't have the terminal cleared.
export default defineConfig(({ command }) => ({
  // A Vite process other than `tauri dev` (headless screenshots) uses its own cache dir, so
  // it can never rewrite the optimized deps a running dev server is serving.
  cacheDir: process.env.OTAKUBOX_VITE_CACHE_DIR || "node_modules/.vite",
  plugins: [
    svelte({
      // Dev: each component injects its own CSS from its JS module. With emitted CSS, a style
      // request that misses vite-plugin-svelte's in-memory cache makes Vite read the raw
      // .svelte file as CSS. Builds compile in one pass, so they keep a real CSS file.
      emitCss: command === "build",
    }),
    devGuard,
  ],
  optimizeDeps: {
    entries: ["index.html", "src/**/*.svelte", "src/**/*.ts", "!src/**/*.test.ts"],
    include: APP_DEPS,
  },
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host ? { protocol: "ws", host, port: 1421 } : undefined,
    watch: { ignored: ["**/src-tauri/**", "**/dev-data/**"] },
  },
  envPrefix: ["VITE_", "TAURI_ENV_*"],
}));
