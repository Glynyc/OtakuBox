#!/usr/bin/env node
// `npm run screenshots`: makes the README's pictures, docs/screenshots/*.png, from the invented
// demo library (`/?mock&allages`: works for all ages only) in a headless Chromium with an empty
// profile of its own. Nothing of a real library can be in them: there's no backend.
// Look at every picture before publishing it. No check can read them.
import { spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { root } from "./private-check.mjs";

const PORT = 14_270;
const [width, height] = [1440, 900];

/** `run` is done in the page once `ready` (a selector) is there. */
const SHOTS = [
  { name: "library", query: "", ready: ".content img" },
  { name: "work", query: "&open=35", ready: "[role=dialog] img" },
  {
    name: "listening", query: "&open=1&listen", ready: "[data-testid=listen-view] .track",
    run: `document.querySelectorAll("[data-testid=listen-view] .track")[1].click(); await wait(4000);`,
  },
  { name: "reader", query: "&open=17&read", ready: "canvas", run: "await wait(1500);" },
  { name: "stats", query: "&stats", ready: "main h2, main h1" },
];

const work = mkdtempSync(join(tmpdir(), "otakubox-screenshots-"));
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const vite = spawn(process.execPath, [join(root, "node_modules", "vite", "bin", "vite.js"), "--port", String(PORT), "--strictPort"], {
  cwd: root, stdio: ["ignore", "ignore", "inherit"], env: { ...process.env, OTAKUBOX_VITE_CACHE_DIR: join(work, "vite") },
});
let chrome;
let failed = false;
try {
  const base = `http://localhost:${PORT}/?mock&allages`;
  for (let i = 0; ; i++) {
    if (await fetch(base).then((r) => r.ok, () => false)) break;
    if (i > 60) throw new Error("the page's server didn't start");
    await wait(250);
  }
  const socket = await startChrome();
  let id = 0;
  const waiting = new Map();
  socket.onmessage = (m) => {
    const answer = JSON.parse(m.data);
    const w = waiting.get(answer.id);
    if (w) answer.error ? w.no(new Error(answer.error.message)) : w.yes(answer.result);
    waiting.delete(answer.id);
  };
  let sessionId;
  const send = (method, params = {}) => new Promise((yes, no) => {
    waiting.set(++id, { yes, no });
    socket.send(JSON.stringify({ id, method, params, ...(sessionId ? { sessionId } : {}) }));
  });
  const { targetId } = await send("Target.createTarget", { url: "about:blank" });
  sessionId = (await send("Target.attachToTarget", { targetId, flatten: true })).sessionId;
  await send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: false });

  const out = join(root, "docs", "screenshots");
  mkdirSync(out, { recursive: true });
  for (const shot of SHOTS) {
    await send("Page.navigate", { url: base + shot.query });
    const { result, exceptionDetails } = await send("Runtime.evaluate", {
      awaitPromise: true, returnByValue: true,
      expression: `(async () => {
        const wait = (ms) => new Promise((r) => setTimeout(r, ms));
        for (let i = 0; !document.querySelector(${JSON.stringify(shot.ready)}); i++) {
          if (i > 100) return "didn't load";
          await wait(100);
        }
        await document.fonts.ready;
        await wait(700);
        ${shot.run ?? ""}
        document.activeElement?.blur();
        await wait(200);
        return "ok";
      })()`,
    });
    if (exceptionDetails || result.value !== "ok") {
      failed = true;
      console.error(`[otakubox] ${shot.name}: ${exceptionDetails?.exception?.description ?? result.value}`);
    }
    const { data } = await send("Page.captureScreenshot", { format: "png" });
    writeFileSync(join(out, `${shot.name}.png`), Buffer.from(data, "base64"));
    console.log(`[otakubox] docs/screenshots/${shot.name}.png`);
  }
  socket.close();
} finally {
  chrome?.kill();
  vite.kill();
  await wait(500);
  rmSync(work, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
}
if (failed) process.exit(1);

function startChrome() {
  const browser = process.env.CHROMIUM || "chromium-browser";
  chrome = spawn(browser, ["--headless=new", "--remote-debugging-port=0", `--user-data-dir=${join(work, "profile")}`, "--no-first-run", "--hide-scrollbars", "--lang=en-US", `--window-size=${width},${height}`, "about:blank"], {
    stdio: ["ignore", "ignore", "pipe"],
  });
  return new Promise((yes, no) => {
    let text = "";
    chrome.on("error", () => no(new Error(`${browser} is needed: sudo dnf install chromium`)));
    chrome.on("exit", () => no(new Error(`${browser} ended:\n${text}`)));
    chrome.stderr.on("data", (d) => {
      text += d;
      const url = text.match(/ws:\/\/\S+/)?.[0];
      if (!url) return;
      const socket = new WebSocket(url);
      socket.onopen = () => yes(socket);
      socket.onerror = () => no(new Error("the browser doesn't answer"));
    });
  });
}
