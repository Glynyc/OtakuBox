// The only door to the backend. Components and stores call `api.*` and nothing else.
//
// In the app these are Rust commands (src-tauri/src/commands.rs). In a plain browser the mock
// backend answers (src/dev/mock-backend.ts), with the invented demo library.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { mockBackend } from "../dev/mock-backend";
import type { Backend } from "./types";

/** False in a plain browser (`npm run dev` without Tauri). */
export const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

const tauriBackend: Backend = {
  listWorks: (query) => invoke("list_works", { query }),
  getWork: (id) => invoke("get_work", { id }),
  stats: () => invoke("library_stats"),
  listCollections: () => invoke("list_collections"),
  createCollection: (name, work) => invoke("create_collection", { name, work }),
  renameCollection: (id, name) => invoke("rename_collection", { id, name }),
  deleteCollection: (id) => invoke("delete_collection", { id }),
  putInCollection: (id, work, on) => invoke("put_in_collection", { id, work, on }),
  previewCodes: (text) => invoke("preview_codes", { text }),
  addCodes: (text) => invoke("add_codes", { text }),
  removeWork: (id) => invoke("remove_work", { id }),
  unlinkInstall: (id) => invoke("unlink_install", { id }),
  setDetails: (id, details) => invoke("set_details", { id, details }),
  pickCustomCover: (id) => invoke("pick_custom_cover", { id }),
  clearCustomCover: (id) => invoke("clear_custom_cover", { id }),
  listRoots: () => invoke("list_roots"),
  addRoot: () => invoke("add_root"),
  removeRoot: (id) => invoke("remove_root", { id }),
  scanRoots: () => invoke("scan_roots"),
  applyScan: (choices) => invoke("apply_scan", { choices }),
  refreshWork: (id) => invoke("refresh_work", { id }),
  refreshLibrary: () => invoke("refresh_library"),
  resumeFetch: () => invoke("resume_fetch"),
  stopFetch: () => invoke("stop_fetch"),
  fetchStatus: () => invoke("fetch_status"),
  onFetchStatus: (cb) => void listen<Parameters<typeof cb>[0]>("fetch-status", (e) => cb(e.payload)),
  onWorkChanged: (cb) => void listen<string>("work-changed", (e) => cb(e.payload)),
  getSettings: () => invoke("get_settings"),
  setSetting: (key, value) => invoke("set_setting", { key, value }),
  exportInfo: () => invoke("export_info"),
  exportLibrary: () => invoke("export_library"),
  chooseImport: () => invoke("choose_import"),
  applyImport: (id) => invoke("apply_import", { id }),
  gameInfo: (installId) => invoke("game_info", { installId }),
  selectInstall: (installId) => invoke("select_install", { installId }),
  chooseTarget: (installId, revision, n) => invoke("choose_target", { installId, revision, n }),
  pickTarget: (installId) => invoke("pick_target", { installId }),
  saveLaunchSettings: (installId, settings) => invoke("save_launch_settings", { installId, settings }),
  makeExecutable: (installId, revision) => invoke("make_executable", { installId, revision }),
  play: (installId, revision, n) => invoke("play", { installId, revision, n }),
  runInstaller: (installId, revision, n) => invoke("run_installer", { installId, revision, n }),
  installRtp: (installId, rtp) => invoke("install_rtp", { installId, rtp }),
  runningJobs: () => invoke("running_jobs"),
  stopJob: (id, force) => invoke("stop_job", { id, force }),
  onJobChanged: (cb) => void listen<Parameters<typeof cb>[0]>("job-changed", (e) => cb(e.payload)),
  onGameChanged: (cb) => void listen<string>("game-changed", (e) => cb(e.payload)),
  openLink: (url) => invoke("open_link", { url }),
  openPrefix: (installId) => invoke("open_prefix", { installId }),
  audioInfo: (installId) => invoke("audio_info", { installId }),
  trackLengths: (installId, revision, version) => invoke("track_lengths", { installId, revision, version }),
  chooseVersion: (installId, revision, version) => invoke("choose_version", { installId, revision, version }),
  listen: (installId, revision, version, track, resume) => invoke("listen", { installId, revision, version, track, resume }),
  playerState: () => invoke("player_state"),
  playerDo: (action) => invoke("player_do", { action }),
  onPlayerChanged: (cb) => void listen<Parameters<typeof cb>[0]>("player-changed", (e) => cb(e.payload)),
  watchVideo: (installId, revision, version, track) => invoke("watch_video", { installId, revision, version, track }),
  openPdf: (installId, revision, n) => invoke("open_pdf", { installId, revision, n }),
  readText: (installId, revision, n, encoding) => invoke("read_text", { installId, revision, n, encoding }),
  workImage: (installId, revision, id) => `otakubox-file://localhost/${installId}/${revision}/${id}`,
  fileSuggestions: (installId, revision) => invoke("file_suggestions", { installId, revision }),
  useCover: (installId, revision, id) => invoke("use_cover", { installId, revision, id }),
  bookInfo: (installId) => invoke("book_info", { installId }),
  pageSizes: (installId, revision, version) => invoke("page_sizes", { installId, revision, version }),
  pageProblem: (installId, revision, version, page) => invoke("page_problem", { installId, revision, version, page }),
  pageImage: (installId, revision, version, page, small) => `otakubox-file://localhost/book/${installId}/${revision}/${small ? "t" : "p"}${version}.${page}`,
  chooseBookVersion: (installId, revision, version) => invoke("choose_book_version", { installId, revision, version }),
  savePage: (installId, revision, version, page) => invoke("save_page", { installId, revision, version, page }),
  saveView: (id, view) => invoke("save_view", { id, view }),
  setFinished: (id, finished) => invoke("set_finished", { id, finished }),
  openFolder: (installId) => invoke("open_folder", { installId }),
  setFullscreen: (on) => invoke("set_fullscreen", { on }),
  compatStatus: () => invoke("compat_status"),
  listProtons: () => invoke("list_protons"),
  accountStatus: () => invoke("account_status"),
  logIn: () => invoke("account_log_in"),
  checkLogin: () => invoke("account_check_login"),
  logOut: () => invoke("account_log_out"),
  syncPurchases: () => invoke("account_sync"),
  listPurchases: () => invoke("list_purchases"),
  addPurchases: (add, skip) => invoke("add_purchases", { add, skip }),
  onAccountChanged: (cb) => void listen<Parameters<typeof cb>[0]>("account-changed", (e) => cb(e.payload)),
  appInfo: () => invoke("app_info"),
  appReady: () => invoke("app_ready"),
};

export const api: Backend = inTauri ? tauriBackend : mockBackend;

/** Backend errors arrive as plain strings (see src-tauri/src/error.rs). */
export function errorText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return String(e);
}
