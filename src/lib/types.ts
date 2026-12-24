// Shapes shared by the frontend and the Rust backend.

/** The filter bar's categories. DLsite's own work-type codes are mapped onto these in dlsite/parse.rs. */
export type WorkType = "game" | "voice" | "manga" | "cg" | "video" | "other";

/** DLsite's three age categories. */
export type AgeRating = "all" | "r15" | "r18";

export type TitleLanguage = "en" | "ja";

/** A cached cover. `localPath` is a file on disk, or a data: URL in the mock. */
export interface ImageRef {
  localPath: string | null;
}

/**
 * pending: not fetched yet. ok: metadata cached. unavailable: DLsite answered with nothing
 * (removed, or restricted in this region). failed: the request or its answer was broken.
 */
export type FetchState = "pending" | "ok" | "unavailable" | "failed";

export interface WorkSummary {
  id: number;
  /** DLsite product code, e.g. RJ99012345. */
  code: string;
  /** The user's own type, or else DLsite's. */
  workType: WorkType;
  /** False: neither the user nor DLsite said what it is, so `workType` is only "other". */
  typeKnown: boolean;
  /** null = unknown (no metadata). */
  ageRating: AgeRating | null;
  /** Without metadata, the folder's name, or else the product code. */
  titleJa: string;
  titleEn: string | null;
  /** Set by hand. Always shown first. */
  customTitle: string | null;
  /** Empty without metadata. */
  circle: string;
  circleEn: string | null;
  /** What the circle is called across the library: a work may give only one of its names. */
  circleNames: { ja: string; en: string | null } | null;
  /** ISO date (YYYY-MM-DD). */
  releaseDate: string | null;
  dateAdded: string;
  /** null: not bought, or DLsite's list doesn't say. */
  dateBought: string | null;
  /** When it was last played, listened to or read, whichever is latest. */
  lastOpened: string | null;
  cover: ImageRef | null;
  /** Folders that are there; 0 = in the library but not installed. */
  installCount: number;
  fetchState: FetchState;
  /** Marked as finished in the reader. */
  finished: boolean;
  /** In the purchase list. */
  owned: boolean;
  /** Bought, but it only opens in DLsite Play. Never true for an installed work. */
  playOnly: boolean;
  /** Without metadata of its own, so the details are the purchase list's. */
  fromPurchases: boolean;
}

export interface Install {
  id: number;
  workId: number;
  /** The work's folder on disk. */
  path: string;
  /** Gone at the last scan. */
  missing: boolean;
}

/** Details set by hand. null or empty: not set, so DLsite's show. A fetch never changes them. */
export interface Details {
  title: string | null;
  circle: string | null;
  voiceActors: string[];
  tags: string[];
  workType: WorkType | null;
}

export interface WorkDetail extends WorkSummary {
  voiceActors: string[];
  tags: string[];
  /** Empty when DLsite has no English ones. */
  tagsEn: string[];
  /** What to filter by for the circle, and for each voice actor and tag above. */
  circleKey: string | null;
  voiceActorKeys: string[];
  tagKeys: string[];
  tagsEnKeys: string[];
  /** The collections it's in, by id. */
  collections: number[];
  /** Times belong to the product code: they need no folder, and survive removing the work. */
  playedS: number;
  lastPlayed: string | null;
  listenedS: number;
  lastListened: string | null;
  finishedAt: string | null;
  description: string | null;
  descriptionEn: string | null;
  hasCustomCover: boolean;
  /** What the user set. The fields above already have it in place of DLsite's. */
  custom: Details;
  fetchedAt: string | null;
  /** The last attempt's problem; null after a success. */
  fetchError: string | null;
  installs: Install[];
  /** The install last played or picked. */
  lastInstallId: number | null;
}

export interface ListQuery {
  /** null = every type. */
  workType: WorkType | null;
  /** Words to find in the titles, in either language. */
  search: string;
  /** Only purchases without a folder. */
  ownedNotInstalled: boolean;
  /** Keys of circles, voice actors and tags (src-tauri/src/db/names.rs). A work has to match every one. */
  circle: string | null;
  voiceActors: string[];
  tags: string[];
  ageRating: AgeRating | null;
  /** Only works in this collection. */
  collection: number | null;
}

/** Playtime, or listening time. They're never added together. */
export interface TimeStat {
  totalS: number;
  /** The part of the total that belongs to works no longer in the library. */
  removedS: number;
  /** The works in the library with the most. */
  top: { work: WorkSummary; seconds: number }[];
}

/** A circle or voice actor, with the works it has in the library. */
export interface NameStat extends NameLabel {
  works: number;
  playedS: number;
  listenedS: number;
}

/** Play-only works count everywhere. */
export interface Stats {
  total: number;
  types: Record<WorkType, number>;
  ages: Record<AgeRating | "unknown", number>;
  installed: number;
  ownedNotInstalled: number;
  finished: number;
  playOnly: number;
  played: TimeStat;
  listened: TimeStat;
  /** Those with the most works; `count` is how many there are in all. */
  circles: { count: number; top: NameStat[] };
  voiceActors: { count: number; top: NameStat[] };
}

/** A group of works the user made. */
export interface Collection {
  id: number;
  name: string;
  /** Its works that are in the library now. */
  count: number;
}

/**
 * One circle, voice actor or tag, whatever language a work names it in. The key is DLsite's ID
 * (`i:…`) or else the name (`n:…`).
 */
export interface NameLabel {
  key: string;
  ja: string;
  en: string | null;
  /** Another one in the library is called the same. */
  shared: boolean;
}

export type NameKind = "circle" | "voiceActor" | "tag";

/** The name filters in use. */
export interface NameFilters {
  circle: NameLabel | null;
  voiceActors: NameLabel[];
  tags: NameLabel[];
}

export interface WorkList {
  works: WorkSummary[];
  /** Library totals per type, whatever the current filter. */
  counts: Record<WorkType, number>;
  total: number;
  ownedNotInstalled: number;
  /** There is a purchase list at all. */
  hasPurchases: boolean;
  filters: NameFilters;
}

export type SortKey = "title" | "circle" | "added" | "released" | "bought" | "opened";

export interface Settings {
  /** Language for titles, circles, tags and descriptions; the other language is the fallback. */
  titleLanguage: TitleLanguage;
  /** Blur covers of R-18 works (for screenshots and screen sharing). */
  blurAdultCovers: boolean;
  /** Minimum grid card width in px. */
  tileSize: number;
  /** Media keys and widget (MPRIS): show only "OtakuBox". On by default. */
  hideMediaInfo: boolean;
  /** The library's order. */
  sort: SortKey;
  /** Against its usual direction (names A to Z, dates newest first). */
  sortReversed: boolean;
}

export type SettingKey = keyof Settings;

export interface AppInfo {
  version: string;
  dataDir: string;
  devBuild: boolean;
}

export interface CodePreview {
  code: string;
  inLibrary: boolean;
}

export interface LibraryRoot {
  id: number;
  path: string;
  lastScanAt: string | null;
}

export interface ScanItem {
  id: number;
  path: string;
  root: string;
  /** Empty for an unmatched folder. */
  codes: string[];
  isFile: boolean;
  /** newFolder: the work is in the library, but this folder isn't linked to it. */
  status: "new" | "newFolder" | "linked" | "unmatched";
}

export interface ScanReport {
  items: ScanItem[];
  errors: string[];
  skipped: string[];
  missing: number;
}

export interface ScanChoice {
  id: number;
  code: string;
}

export interface FetchStatus {
  running: boolean;
  done: number;
  total: number;
  current: string | null;
  message: string | null;
  /** Works never fetched yet. */
  pending: number;
}

// ── Opening games (src-tauri/src/launch/mod.rs) ──

export type Runner = "native" | "umu" | "wine" | "custom";

/** A file the panel offers. It's picked by its number; the page never sends a path. */
export interface FileChoice {
  n: number;
  name: string;
  windows: boolean;
  /** In the work's Wine prefix, not in its folder. */
  installed: boolean;
  /** Put there by the last installer. */
  new: boolean;
}

/** An RPG Maker RTP the game names but its prefix doesn't have. */
export interface MissingRtp {
  id: string;
  /** e.g. "RPG Maker VX Ace" */
  label: string;
  /** ready: the setup file used last time is still there. gone: it isn't. */
  setup: "ready" | "gone" | "none";
}

export interface GameInfo {
  installId: number;
  /** Which list the numbers belong to. */
  revision: number;
  /** archives: has to be unpacked first. installer: only setup programs. */
  state: "ready" | "installer" | "archives" | "nothing" | "missing";
  /** What Play starts: the user's choice, or else the suggestion. */
  target: FileChoice | null;
  targetSaved: boolean;
  targetMissing: boolean;
  choices: FileChoice[];
  installers: FileChoice[];
  canInstall: boolean;
  /** Files that need execute permission before Play works. */
  needsExec: string[];
  /** The drive doesn't let programs run from it. */
  noexec: boolean;
  /** In effect. */
  runner: Runner;
  defaultRunner: Runner;
  /** null: the default. */
  chosenRunner: Runner | null;
  args: string;
  customCommand: string;
  proton: string | null;
  /** null: on for Windows programs, off for native ones. */
  japaneseLocale: boolean | null;
  /** What set up the work's prefix, if there is one. */
  prefixBy: "umu" | "wine" | null;
  /** Only a hint: some games bring the files along. */
  missingRtps: MissingRtp[];
  /** An installer just ended, and Wine may not have written down what it installed. */
  checkingRtps: boolean;
}

export interface LaunchSettings {
  runner: Runner | null;
  args: string;
  customCommand: string;
  proton: string | null;
  japaneseLocale: boolean | null;
}

/** A running game or installer. */
export interface Job {
  id: string;
  code: string;
  installId: number;
  installer: boolean;
  tool: "Proton" | "Wine" | null;
  /** The program itself hasn't appeared yet. */
  preparing: boolean;
  stopped: boolean;
  playedS: number;
  ended: boolean;
  /** Why it failed. */
  message: string | null;
}

// ── Listening (src-tauri/src/media) ──

/** A folder with playable files, or one format of it. Picked by its place in the list. */
export interface AudioVersion {
  name: string;
  /** e.g. "WAV" */
  format: string;
  video: boolean;
  tracks: { name: string; video: boolean }[];
  /** Where the user stopped in this version. */
  resume: { track: number; positionMs: number } | null;
}

/** What a click on a video in the track list does: only its sound, or the system's player. */
export type ListMode = "listen" | "watch";

export interface AudioInfo {
  installId: number;
  /** Which list the numbers belong to. */
  revision: number;
  /** archives: has to be unpacked first. */
  state: "ready" | "archives" | "nothing" | "missing";
  /** Best first. */
  versions: AudioVersion[];
  /** The user's choice, or else where to start. */
  version: number;
  images: string[];
  texts: string[];
  pdfs: string[];
  /** What the files look like. */
  guess: WorkType | null;
}

export interface TextFile {
  text: string;
  encoding: string;
  /** Only the first part of a very long file. */
  cut: boolean;
}

/** What the files' tags and folders offer. Nothing is used unless the user picks it. */
export interface Suggestions {
  titles: string[];
  artists: string[];
  /** Names after "CV:". */
  voiceActors: string[];
  /** `id` is for `workImage` and `useCover`. */
  covers: { id: string; name: string }[];
}

// ── Reading (src-tauri/src/media/reading.rs) ──

export type Layout = "single" | "double" | "scroll";
export type Direction = "rtl" | "ltr";
export type Fit = "width" | "height" | "original";

/** How pages are shown. */
export interface View {
  layout: Layout;
  direction: Direction;
  fit: Fit;
  /** 1 = as `fit` says. */
  zoom: number;
  /** Two pages: the first one stands alone. */
  coverOffset: boolean;
}

/** An image folder, or one inside a ZIP/CBZ. */
export interface BookVersion {
  /** For commands and page addresses; not its place in the list. */
  n: number;
  name: string;
  /** e.g. "JPG", "PNG · ZIP" */
  format: string;
  pages: number;
  /** Width and height of the first page. */
  size: [number, number] | null;
  /** The page the user is on, if not the first. */
  resume: number | null;
}

export interface BookInfo {
  installId: number;
  revision: number;
  /** archives: has to be unpacked first, or `problems` says what's wrong. */
  state: "ready" | "archives" | "nothing" | "missing";
  /** Best first. */
  versions: BookVersion[];
  /** Place in `versions`: the user's choice, or else where to start. */
  version: number;
  /** Archives that can't be opened. */
  problems: { name: string; text: string }[];
  /** null: not chosen. */
  view: { [K in keyof View]: View[K] | null };
  finishedAt: string | null;
}

export interface PageInfo {
  name: string;
  /** null: it can't be read. */
  size: [number, number] | null;
}

export type LoopMode = "off" | "one" | "all";

/** outputGone, outputChanged: it paused so that sound never jumps to other speakers. */
export type PlayerNotice = "outputGone" | "outputChanged" | "slept";

export interface NowPlaying {
  code: string;
  workId: number;
  installId: number;
  version: number;
  index: number;
  count: number;
  title: string;
  track: string;
  artist: string;
  /** A file on disk. */
  cover: string | null;
  video: boolean;
  playing: boolean;
  loading: boolean;
  positionMs: number;
  lengthMs: number | null;
  /** False: an estimate, and there may be more after it. */
  lengthExact: boolean;
  sleepLeftS: number | null;
  sleepAtEnd: boolean;
  /** Why it paused by itself. */
  notice: PlayerNotice | null;
  error: string | null;
  /** False: audio outputs can't be watched here. */
  guarded: boolean;
}

export interface PlayerState {
  now: NowPlaying | null;
  volume: number;
  speed: number;
  loop: LoopMode;
  /** False: videos can't be slowed down; a GStreamer plugin is missing. */
  slowVideos: boolean;
}

export type PlayerAction =
  | { do: "play" | "pause" | "toggle" | "next" | "previous" | "sleepAtEnd" | "close" }
  | { do: "jump"; n: number }
  | { do: "seek" | "skip"; ms: number }
  | { do: "volume" | "speed"; value: number }
  | { do: "loop"; mode: LoopMode }
  | { do: "sleepIn"; minutes: number | null };

export interface DepCheck {
  id: string;
  name: string;
  ok: boolean;
  detail: string;
  /** The command to run when it's missing. */
  fix: string | null;
  optional: boolean;
  link: string | null;
}

export interface ProtonOption {
  value: string;
  label: string;
}

/** Everything the frontend can ask for. Rust commands in the app, src/dev/mock-backend.ts in a browser. */
/** What the last complete purchase sync brought. */
export interface SyncReport {
  at: string;
  purchases: number;
  new: number;
  /** DLsite returned no details for these: blocked in this region, or gone. */
  missing: number;
  /** Codes OtakuBox doesn't support. */
  unsupported: number;
  /** Product codes that stopped being Play-only because a purchase field changed. */
  lostPlayOnly: string[];
}

/** A purchase that isn't in the library. */
export interface PurchaseItem {
  code: string;
  /** null: DLsite returned no details. */
  titleJa: string | null;
  titleEn: string | null;
  circle: string | null;
  circleEn: string | null;
  workType: WorkType | null;
  ageRating: AgeRating | null;
  /** ISO date. */
  bought: string | null;
  playOnly: boolean;
  /** Left out in an earlier review, or removed from the library. */
  skipped: boolean;
}

/** The optional DLsite login. The page never gets the cookies. */
export interface AccountStatus {
  loggedIn: boolean;
  /** memory: there's no keyring, so it's gone when the app closes. */
  kept: "keyring" | "memory" | null;
  keyringError: string | null;
  /** DLsite's login window is open. */
  loginOpen: boolean;
  /** A purchase sync is running. */
  running: boolean;
  /** DLsite didn't accept the login any more. */
  expired: boolean;
  message: string | null;
  lastSync: SyncReport | null;
  /** Purchases waiting in the review list. */
  toReview: number;
}

/** Said before exporting. */
export interface ExportInfo {
  works: number;
  /** Works whose title won't be in the file. */
  onlyCode: number;
  /** Those of them with a title from the purchase list. */
  fromPurchases: number;
}

/** What an import adds; the preview and the result are the same numbers. */
export interface ImportReport {
  /** False: the library has all of it already. */
  anything: boolean;
  works: number;
  /** In the library already. */
  known: number;
  details: number;
  collections: number;
  members: number;
  playSessions: number;
  listenSessions: number;
  finished: number;
  /** Works that aren't in the library, whose times and marks are kept. */
  removed: number;
  /** Works to ask DLsite about afterwards: only the cover, or everything. */
  covers: number;
  unfetched: number;
}

export interface ImportPreview {
  id: number;
  name: string;
  exportedAt: string;
  report: ImportReport;
}

export interface Backend {
  listWorks(query: ListQuery): Promise<WorkList>;
  getWork(id: number): Promise<WorkDetail>;
  stats(): Promise<Stats>;
  /** By name. */
  listCollections(): Promise<Collection[]>;
  /** Makes one, with this work in it if there is one. Returns its id. */
  createCollection(name: string, work: number | null): Promise<number>;
  renameCollection(id: number, name: string): Promise<void>;
  /** Its works stay in the library. */
  deleteCollection(id: number): Promise<void>;
  /** Puts a work in, or takes it out. */
  putInCollection(id: number, work: number, on: boolean): Promise<void>;
  previewCodes(text: string): Promise<CodePreview[]>;
  addCodes(text: string): Promise<number>;
  removeWork(id: number): Promise<void>;
  unlinkInstall(id: number): Promise<void>;
  setDetails(id: number, details: Details): Promise<void>;
  /** Opens an image picker. False: cancelled. */
  pickCustomCover(id: number): Promise<boolean>;
  clearCustomCover(id: number): Promise<void>;
  listRoots(): Promise<LibraryRoot[]>;
  /** Opens a folder picker. False: cancelled. */
  addRoot(): Promise<boolean>;
  removeRoot(id: number): Promise<void>;
  scanRoots(): Promise<ScanReport>;
  applyScan(choices: ScanChoice[]): Promise<{ works: number; folders: number }>;
  refreshWork(id: number): Promise<void>;
  refreshLibrary(): Promise<void>;
  resumeFetch(): Promise<void>;
  stopFetch(): Promise<void>;
  fetchStatus(): Promise<FetchStatus>;
  onFetchStatus(cb: (s: FetchStatus) => void): void;
  /** Called with a product code whenever that work's data changes. */
  onWorkChanged(cb: (code: string) => void): void;
  getSettings(): Promise<Settings>;
  setSetting<K extends SettingKey>(key: K, value: Settings[K]): Promise<void>;
  exportInfo(): Promise<ExportInfo>;
  /** Opens a save dialog. The file's path; null: cancelled. */
  exportLibrary(): Promise<string | null>;
  /** Opens a file picker and checks the file. Null: cancelled. Changes nothing. */
  chooseImport(): Promise<ImportPreview | null>;
  /** Imports the file of the last preview, after a backup. */
  applyImport(id: number): Promise<{ report: ImportReport; backup: string }>;
  gameInfo(installId: number): Promise<GameInfo>;
  selectInstall(installId: number): Promise<void>;
  chooseTarget(installId: number, revision: number, n: number): Promise<void>;
  /** Opens a file picker. False: cancelled. */
  pickTarget(installId: number): Promise<boolean>;
  saveLaunchSettings(installId: number, settings: LaunchSettings): Promise<void>;
  /** Adds execute permission to the files in `needsExec`. */
  makeExecutable(installId: number, revision: number): Promise<void>;
  play(installId: number, revision: number, n: number | null): Promise<Job>;
  /** `n` null: opens a file picker. The answer is null when that was cancelled. */
  runInstaller(installId: number, revision: number, n: number | null): Promise<Job | null>;
  /** Asks for a setup file unless the last one is still there. Null: cancelled. */
  installRtp(installId: number, rtp: string): Promise<Job | null>;
  runningJobs(): Promise<Job[]>;
  stopJob(id: string, force: boolean): Promise<void>;
  onJobChanged(cb: (job: Job) => void): void;
  /** Called with a product code when its `gameInfo` changed without a job ending. */
  onGameChanged(cb: (code: string) => void): void;
  /** Opens a web page in the system browser, never inside the app's webview. */
  openLink(url: string): Promise<void>;
  openPrefix(installId: number): Promise<void>;
  audioInfo(installId: number): Promise<AudioInfo>;
  /** Seconds; null where a file doesn't say. */
  trackLengths(installId: number, revision: number, version: number): Promise<(number | null)[]>;
  chooseVersion(installId: number, revision: number, version: number): Promise<void>;
  /** `resume`: from the saved position, if this is the saved track. */
  listen(installId: number, revision: number, version: number, track: number, resume: boolean): Promise<void>;
  playerState(): Promise<PlayerState>;
  playerDo(action: PlayerAction): Promise<void>;
  onPlayerChanged(cb: (s: PlayerState) => void): void;
  /** Opens a video in the system's player and pauses ours. */
  watchVideo(installId: number, revision: number, version: number, track: number): Promise<void>;
  openPdf(installId: number, revision: number, n: number): Promise<void>;
  readText(installId: number, revision: number, n: number, encoding: string | null): Promise<TextFile>;
  /** The address of a picture: `i<n>`, or an id from the suggestions. */
  workImage(installId: number, revision: number, id: string): string;
  fileSuggestions(installId: number, revision: number): Promise<Suggestions>;
  /** Copies a picture into the data folder as the work's cover. */
  useCover(installId: number, revision: number, id: string): Promise<void>;
  bookInfo(installId: number): Promise<BookInfo>;
  pageSizes(installId: number, revision: number, version: number): Promise<PageInfo[]>;
  /** Why a page didn't show. */
  pageProblem(installId: number, revision: number, version: number, page: number): Promise<string>;
  /** The address of a page, or of its thumbnail. */
  pageImage(installId: number, revision: number, version: number, page: number, small?: boolean): string;
  chooseBookVersion(installId: number, revision: number, version: number): Promise<void>;
  savePage(installId: number, revision: number, version: number, page: number): Promise<void>;
  saveView(workId: number, view: View): Promise<void>;
  setFinished(workId: number, finished: boolean): Promise<void>;
  /** Opens the work's folder in the file manager. */
  openFolder(installId: number): Promise<void>;
  setFullscreen(on: boolean): Promise<void>;
  compatStatus(): Promise<DepCheck[]>;
  listProtons(): Promise<ProtonOption[]>;
  accountStatus(): Promise<AccountStatus>;
  /** Opens DLsite's own login page in its own window. */
  logIn(): Promise<void>;
  /** Checks the open login window once more. */
  checkLogin(): Promise<void>;
  logOut(): Promise<void>;
  /** Asks for the purchase list in the background. Adds nothing to the library. */
  syncPurchases(): Promise<void>;
  listPurchases(): Promise<PurchaseItem[]>;
  /** Adds the ticked ones and remembers the others as skipped. Returns how many are new. */
  addPurchases(add: string[], skip: string[]): Promise<number>;
  onAccountChanged(cb: (s: AccountStatus) => void): void;
  appInfo(): Promise<AppInfo>;
  appReady(): Promise<void>;
}
