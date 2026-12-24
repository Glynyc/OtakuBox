// Stand-in for the Rust backend in a plain browser (`/?mock`): the invented demo library from
// src/lib/mock.ts, with a pretend scan and fetch. Nothing is saved except the settings.
import { findCodes } from "../lib/codes";
import { coverFor } from "../lib/covers";
import { MOCK_LIBRARY_ROOT, allAgesLibrary, mockLibrary } from "../lib/mock";
import { normalize, textMatches } from "../lib/search";
import type { AccountStatus, AudioInfo, AudioVersion, Backend, BookInfo, BookVersion, Details, FetchStatus, FileChoice, GameInfo, Job, MissingRtp, NameLabel, PageInfo, PlayerState, PurchaseItem, ScanReport, Settings, Stats, WorkDetail, WorkSummary } from "../lib/types";
import { countByType } from "../lib/worktype";

const SETTINGS_KEY = "otakubox.settings";

export const DEFAULT_SETTINGS: Settings = {
  titleLanguage: "en",
  blurAdultCovers: false,
  tileSize: 240,
  hideMediaInfo: true,
  sort: "added",
  sortReversed: false,
};

// Invented Japanese names for a few of the demo library's circles and tags. The first work is
// named in both languages, the others in English only, and a filter finds them all the same.
const JAPANESE: Record<string, string> = {
  "Komorebi Audio": "こもれび音声",
  Binaural: "バイノーラル",
  Healing: "癒し",
  Rain: "雨",
  Whispering: "ささやき",
};
const ENGLISH = Object.fromEntries(Object.entries(JAPANESE).map(([en, ja]) => [normalize(ja), en]));
/** The key of a name's group: its English name, if it has two. A key stays itself. */
const keyOf = (nameOrKey: string) => {
  const name = normalize(nameOrKey.replace(/^n:/, ""));
  return `n:${normalize(ENGLISH[name] ?? name)}`;
};
function labelOf(key: string): NameLabel {
  const name = key.replace(/^[in]:/, "");
  const en = Object.keys(JAPANESE).find((e) => keyOf(e) === keyOf(name));
  return en ? { key, ja: JAPANESE[en], en, shared: false } : { key, ja: name, en: null, shared: false };
}
/** Every name of a group, for the search. */
const spellings = (name: string) => [labelOf(keyOf(name)).ja, labelOf(keyOf(name)).en];

/** `?mock&allages`: only works for all ages, and more of them, for the README's screenshots. */
const allAges = typeof location !== "undefined" && new URLSearchParams(location.search).has("allages");
const library = allAges ? [...mockLibrary, ...allAgesLibrary] : mockLibrary;
/** The library without what `allages` leaves out. The rest keeps its IDs. */
const shownWorks = (list: WorkDetail[]) => (allAges ? list.filter((w) => w.ageRating === "all") : list);

/** Invented seconds played and listened. `gone` is a work that was removed. */
const PLAYED: Record<string, number> = { RJ99000008: 12_060, RJ99000007: 5_400, VJ99000001: 30_600, gone: 2_400 };
const LISTENED: Record<string, number> = { RJ99000001: 9_300, RJ99000003: 21_000, RJ99000006: 45, VJ99000001: 600 };
const LAST: Record<string, string> = { RJ99000008: "2026-11-30T20:00:00Z", RJ99000007: "2026-10-02T20:00:00Z", VJ99000001: "2026-12-21T19:00:00Z", RJ99000001: "2026-12-20T22:00:00Z", RJ99000003: "2026-12-01T22:00:00Z", RJ99000006: "2026-09-09T22:00:00Z" };
if (allAges) {
  Object.assign(PLAYED, { RJ99000008: 0, VJ99000001: 0, VJ99000101: 41_400, RJ99000103: 19_500, RJ99000009: 12_900, RJ99000102: 8_100 });
  Object.assign(LISTENED, { RJ99000003: 0, RJ99000006: 0, VJ99000001: 0, RJ99000001: 25_200, RJ99000104: 17_400, RJ99000005: 13_500, RJ99000101: 3_300 });
  Object.assign(LAST, { VJ99000101: "2026-12-22T21:00:00Z", RJ99000103: "2026-12-14T20:00:00Z", RJ99000009: "2026-11-08T20:00:00Z", RJ99000102: "2026-10-19T20:00:00Z", RJ99000104: "2026-12-19T22:00:00Z", RJ99000005: "2026-12-11T22:00:00Z", RJ99000101: "2026-09-21T08:00:00Z" });
}
const FINISHED = allAges ? ["BJ99000001", "BJ99000101"] : ["BJ99000002"];
/** They belong to the product code, so they're there for a work that's added back too. */
const times = (code: string) => ({ playedS: PLAYED[code] ?? 0, lastPlayed: PLAYED[code] ? LAST[code] : null, listenedS: LISTENED[code] ?? 0, lastListened: LISTENED[code] ? LAST[code] : null });

const noDetails = (): Details => ({ title: null, circle: null, voiceActors: [], tags: [], workType: null });

let works: WorkDetail[] = shownWorks(library.map((m, i): WorkDetail => {
  const id = i + 1;
  const path = `${MOCK_LIBRARY_ROOT}/${m.unavailable ? m.titleJa : m.code}`;
  const has = !m.unavailable;
  const both = i === 0;
  const ja = (name: string) => (both ? (JAPANESE[name] ?? name) : name);
  return {
    id,
    code: m.code,
    workType: m.workType,
    typeKnown: has,
    custom: noDetails(),
    ageRating: has ? m.ageRating : null,
    titleJa: m.titleJa,
    titleEn: m.titleEn ?? null,
    customTitle: null,
    circle: ja(m.circle),
    circleEn: both ? m.circle : null,
    circleKey: null,
    voiceActorKeys: [],
    tagKeys: [],
    tagsEnKeys: [],
    collections: [],
    circleNames: null,
    releaseDate: m.releaseDate || null,
    // Three at a time, like a scan that adds several at once.
    dateAdded: `2026-11-${String(28 - Math.floor(i / 3)).padStart(2, "0")}T12:00:00Z`,
    dateBought: null,
    lastOpened: null,
    ...times(m.code),
    finishedAt: FINISHED.includes(m.code) ? "2026-12-18T20:00:00Z" : null,
    cover: has ? { localPath: coverFor(m.titleEn ?? m.titleJa) } : null,
    installCount: m.installed === false ? 0 : 1,
    fetchState: has ? "ok" : "unavailable",
    finished: FINISHED.includes(m.code),
    owned: false,
    playOnly: false,
    fromPurchases: false,
    voiceActors: m.voiceActors ?? [],
    tags: m.tags.map(ja),
    tagsEn: both ? m.tags : [],
    description: m.description || null,
    descriptionEn: null,
    hasCustomCover: false,
    fetchedAt: has ? "2026-12-01T12:00:00Z" : null,
    fetchError: has ? null : "Not available from DLsite (removed, or restricted in your region).",
    installs: m.installed === false ? [] : [{ id, workId: id, path, missing: false }],
    lastInstallId: null,
  };
}));
/** A portrait cover (books), to check that it's shown whole. */
const portrait = `<svg xmlns="http://www.w3.org/2000/svg" width="316" height="450"><rect width="316" height="450" fill="#a34d5e"/><rect x="14" y="14" width="288" height="422" fill="none" stroke="#fff" stroke-width="6"/></svg>`;
const book = works.find((w) => w.code.startsWith("BJ"));
if (book && !allAges) book.cover = { localPath: `data:image/svg+xml,${encodeURIComponent(portrait)}` };

/** Two invented collections. They hold product codes, so a removed work keeps its place. */
let groups: { id: number; name: string; codes: string[] }[] = [
  { id: 1, name: "Rainy evenings", codes: ["RJ99000001", "RJ99000002", "BJ99000001", "RJ99000104"] },
  { id: 2, name: "読みたい", codes: ["BJ99000002", "BJ99000001"] },
];
function groupName(name: string, own: number | null = null): string {
  if (!name.trim()) throw "Give the collection a name.";
  const same = groups.find((g) => g.id !== own && normalize(g.name) === normalize(name.trim()));
  if (same) throw `There is already a collection called “${same.name}”.`;
  return name.trim();
}

/** Two invented circles that share a name, told apart by their IDs. */
const CIRCLE_IDS: Record<string, string> = { BJ99000001: "RG99001", BJ99000002: "RG99001", RJ99000010: "RG99002", RJ99000011: "RG99002" };
const circleKey = (w: WorkDetail) => (!w.circle ? null : CIRCLE_IDS[w.code] && !w.custom.circle ? `i:${CIRCLE_IDS[w.code]}` : keyOf(w.circle));
const circleLabel = (key: string): NameLabel => (key.startsWith("i:") ? { key, ja: works.find((w) => circleKey(w) === key)?.circle ?? key.slice(2), en: null, shared: false } : labelOf(key));

/** As a work spells it, unless it has two names. */
function spelled(key: string): NameLabel {
  const l = circleLabel(key);
  const said = works.flatMap((w) => [w.circle, ...w.voiceActors, ...w.tags]).find((n) => normalize(n) === normalize(l.ja));
  const ids = new Set(works.map(circleKey).filter((k) => k && normalize(circleLabel(k).ja) === normalize(l.ja)));
  return { ...l, ja: said ?? l.ja, shared: ids.size > 1 };
}

function pretendStats(): Stats {
  works.forEach(rekey);
  const time = (by: Record<string, number>) => {
    const top = works.filter((w) => by[w.code]).map((w) => ({ work: summary(w), seconds: by[w.code] })).sort((a, b) => b.seconds - a.seconds);
    const totalS = Object.values(by).reduce((a, b) => a + b, 0);
    return { totalS, removedS: totalS - top.reduce((a, t) => a + t.seconds, 0), top: top.slice(0, 10) };
  };
  const names = (keys: (w: WorkDetail) => string[]) => {
    const all = [...new Set(works.flatMap(keys))].map((key) => {
      const own = works.filter((w) => keys(w).includes(key));
      const sum = (by: Record<string, number>) => own.reduce((a, w) => a + (by[w.code] ?? 0), 0);
      return { ...spelled(key), works: own.length, playedS: sum(PLAYED), listenedS: sum(LISTENED) };
    });
    return { count: all.length, top: all.sort((a, b) => b.works - a.works || a.ja.localeCompare(b.ja)).slice(0, 10) };
  };
  const ages = { all: 0, r15: 0, r18: 0, unknown: 0 };
  for (const w of works) ages[w.ageRating ?? "unknown"]++;
  const count = (f: (w: WorkDetail) => boolean) => works.filter(f).length;
  return {
    total: works.length, types: countByType(works), ages, installed: count((w) => w.installCount > 0), ownedNotInstalled: count((w) => w.owned && !w.installCount),
    finished: count((w) => w.finished), playOnly: count((w) => w.playOnly), played: time(PLAYED), listened: time(LISTENED),
    circles: names((w) => (w.circleKey ? [w.circleKey] : [])), voiceActors: names((w) => w.voiceActorKeys),
  };
}

/** The keys of a work's names, its collections and dates, as they are now. */
function rekey(w: WorkDetail): WorkDetail {
  const names = w.circle ? spelled(circleKey(w)!) : null;
  const lastOpened = [w.lastPlayed, w.lastListened, w.finishedAt].filter((d) => d !== null).sort().pop() ?? null;
  return Object.assign(w, { circleNames: names && { ja: names.ja, en: names.en }, lastOpened, circleKey: circleKey(w), voiceActorKeys: w.voiceActors.map(keyOf), tagKeys: w.tags.map(keyOf), tagsEnKeys: w.tagsEn.map(keyOf), collections: groups.filter((g) => g.codes.includes(w.code)).map((g) => g.id) });
}

function summary(w: WorkDetail): WorkSummary {
  const { voiceActors: _v, tags: _t, tagsEn: _te, circleKey: _ck, voiceActorKeys: _vk, tagKeys: _tk, tagsEnKeys: _tek, collections: _co, playedS: _ps, lastPlayed: _lp, listenedS: _ls, lastListened: _ll, finishedAt: _fa, description: _d, descriptionEn: _de, installs: _i, lastInstallId: _l, hasCustomCover: _c, custom: _cu, fetchedAt: _f, fetchError: _e, ...rest } = w;
  return rest;
}

function find(id: number): WorkDetail {
  const w = works.find((x) => x.id === id);
  if (!w) throw `Work ${id} isn't in the library.`;
  return w;
}

function readSettings(): Settings {
  try {
    const saved = JSON.parse(localStorage.getItem(SETTINGS_KEY) ?? "{}") as Partial<Settings>;
    return { ...DEFAULT_SETTINGS, ...saved };
  } catch {
    return { ...DEFAULT_SETTINGS };
  }
}

// ── Pretend fetch: one work per 1.5 s ──
let status: FetchStatus = { running: false, done: 0, total: 0, current: null, message: null, pending: 0 };
let queue: WorkDetail[] = [];
let onStatus: (s: FetchStatus) => void = () => {};
let onChanged: (code: string) => void = () => {};

function send(change: Partial<FetchStatus>) {
  status = { ...status, ...change, pending: works.filter((w) => w.fetchState === "pending").length };
  onStatus({ ...status });
}

function next() {
  const w = queue.shift();
  if (!w) return send({ running: false, current: null });
  send({ running: true, current: w.code, message: null });
  setTimeout(() => {
    if (w.fetchState === "pending") {
      Object.assign(w, { fetchState: "ok", titleJa: `新しい作品 ${w.code.slice(-3)}`, titleEn: `New Work ${w.code.slice(-3)}`, circle: "Demo Circle", ageRating: "all", workType: "voice", typeKnown: true } satisfies Partial<WorkDetail>);
    }
    send({ done: status.done + 1 });
    onChanged(w.code);
    next();
  }, 1500);
}

function enqueue(list: WorkDetail[]) {
  if (!list.length) return;
  queue.push(...list);
  if (status.running) return send({ total: status.total + list.length });
  status = { ...status, done: 0, total: list.length };
  next();
}

const removed = new Map<string, WorkDetail>();
function add(code: string): WorkDetail {
  const existing = works.find((w) => w.code === code);
  if (existing) return existing;
  const id = Math.max(0, ...works.map((w) => w.id)) + 1;
  const before = removed.get(code);
  if (before) {
    // Added back: what's known about it is still there, its folder and own details aren't.
    works = [{ ...before, id, installs: [], installCount: 0, lastInstallId: null, dateAdded: new Date().toISOString() }, ...works];
    return works[0];
  }
  const w: WorkDetail = {
    id, code, workType: "other", typeKnown: false, custom: noDetails(), ageRating: null, titleJa: code, titleEn: null, customTitle: null, circle: "", circleEn: null, circleNames: null,
    dateAdded: new Date().toISOString(), dateBought: null, lastOpened: null, ...times(code), finishedAt: null, releaseDate: null, cover: null, installCount: 0, fetchState: "pending", finished: false, owned: false, playOnly: false, fromPurchases: false, voiceActors: [], tags: [], tagsEn: [], circleKey: null, voiceActorKeys: [], tagKeys: [], tagsEnKeys: [], collections: [], description: null,
    descriptionEn: null, hasCustomCover: false, fetchedAt: null, fetchError: null, installs: [], lastInstallId: null,
  };
  works = [w, ...works];
  return w;
}

// ── Pretend games: one work per panel state ──
const file = (n: number, name: string, windows = true, more: Partial<FileChoice> = {}): FileChoice => ({ n, name, windows, installed: false, new: false, ...more });
const gameBase: Omit<GameInfo, "installId"> = {
  revision: 1, state: "ready", target: null, targetSaved: false, targetMissing: false, choices: [], installers: [], canInstall: true,
  needsExec: [], noexec: false, runner: "umu", defaultRunner: "umu", chosenRunner: null, args: "", customCommand: "", proton: null,
  japaneseLocale: null, prefixBy: null, missingRtps: [], checkingRtps: false,
};
const vxAce: MissingRtp = { id: "rgss3/rpgvxace", label: "RPG Maker VX Ace", setup: "none" };
const windowsGame: Partial<GameInfo> = { choices: [file(0, "Game.exe"), file(1, "tool/viewer.exe")], target: file(0, "Game.exe") };
const games: Record<string, Partial<GameInfo>> = {
  // A Ren'Py game whose program lost its execute permission.
  RJ99000007: {
    choices: [file(0, "StardustPost-1.0/StardustPost.sh", false), file(1, "StardustPost-1.0/StardustPost.exe")],
    target: file(0, "StardustPost-1.0/StardustPost.sh", false), needsExec: ["StardustPost-1.0/lib/py3-linux-x86_64/StardustPost"],
    runner: "native", defaultRunner: "native",
  },
  RJ99000008: { ...windowsGame, targetSaved: true, prefixBy: "umu" },
  VJ99000101: { ...windowsGame, targetSaved: true, prefixBy: "umu" },
  VJ99000001: { state: "installer", installers: [file(0, "setup.exe")] },
  RJ99000009: { state: "archives", canInstall: false },
  RE99000001: { state: "nothing", canInstall: false },
  VJ99000090: { ...windowsGame, missingRtps: [vxAce] },
};
const infos = new Map<number, GameInfo>();

function game(installId: number): GameInfo {
  let g = infos.get(installId);
  if (!g) {
    const code = works.find((w) => w.installs.some((i) => i.id === installId))?.code ?? "";
    g = { ...gameBase, state: "nothing", canInstall: false, ...structuredClone(games[code] ? { state: "ready", canInstall: true, ...games[code] } : {}), installId };
    infos.set(installId, g);
  }
  return g;
}

/** `?mock&rtp=<ready|gone>`: as if an RTP setup file had been used before. */
const rtpSetup = typeof location !== "undefined" ? new URLSearchParams(location.search).get("rtp") : null;
if (rtpSetup === "ready" || rtpSetup === "gone") vxAce.setup = rtpSetup;
let onGame: (code: string) => void = () => {};

/** The launch that fails: `?mock&fail`. */
const failing = typeof location !== "undefined" && new URLSearchParams(location.search).has("fail");
let jobs: Job[] = [];
let onJob: (j: Job) => void = () => {};

function update(id: string, change: Partial<Job>) {
  const j = jobs.find((x) => x.id === id);
  if (!j) return;
  Object.assign(j, change);
  if (j.ended) jobs = jobs.filter((x) => x !== j);
  onJob({ ...j });
}

function startJob(installId: number, installer: boolean): Job {
  const g = game(installId);
  const work = works.find((w) => w.installs.some((i) => i.id === installId));
  if (!work) throw "That folder isn't linked any more.";
  const tool = installer || g.runner === "umu" ? "Proton" : g.runner === "wine" ? "Wine" : null;
  const job: Job = { id: crypto.randomUUID(), code: work.code, installId, installer, tool, preparing: true, stopped: false, playedS: 0, ended: false, message: null };
  jobs.push(job);
  setTimeout(() => {
    if (failing) return update(job.id, { ended: true, message: "The game didn't start. Exit code 1.\n\nerr:module:import_dll Library demo.dll not found" });
    update(job.id, { preparing: false });
    if (!installer) return;
    setTimeout(() => {
      g.prefixBy = "umu";
      if (!g.target) g.choices = [file(5, "C:/Program Files (x86)/Harumachi/Sakura.exe", true, { installed: true, new: true }), file(6, "C:/Program Files (x86)/Harumachi/manual.exe", true, { installed: true, new: true })];
      update(job.id, { ended: true });
    }, 3000);
  }, 3000);
  return { ...job };
}

/** What works looked like before the user's own details. */
const originals = new Map<number, Partial<WorkDetail>>();

// ── Pretend listening: one work per state ──
const audioVersion = (name: string, format: string, names: string[], video = false): AudioVersion => ({ name, format, video, tracks: names.map((n) => ({ name: n, video })), resume: null });
const TRACKS = ["01 いらっしゃいませ", "02 雨の音とコーヒー", "03 本のページ", "04 窓ぎわの席", "05 閉店まぎわ", "10 おやすみなさい"];
const audios: Record<string, Partial<AudioInfo>> = {
  RJ99000001: {
    versions: [audioVersion("[本編] SEあり", "WAV", TRACKS), audioVersion("[本編] SEなし", "WAV", TRACKS), audioVersion("mp3", "MP3", TRACKS), audioVersion("おまけ", "MP3", ["フリートーク"]), audioVersion("English", "AVI", ["01 Welcome", "02 Rain and Coffee"], true)],
    images: ["ジャケット.jpg", "イラスト / 店内.png"], texts: ["台本 / 01.txt", "台本 / 02.txt", "読んでね.txt"], pdfs: ["ブックレット.pdf"],
  },
  // Only videos, with subtitles.
  RJ99000002: { versions: [audioVersion("Chinese Simplified", "AVI", ["00 介绍", "01 放学后"], true), audioVersion("English", "AVI", ["00 Introduction", "01 After School"], true), audioVersion("Japanese", "AVI", ["00 はじめに", "01 放課後"], true)] },
  RJ99000005: { versions: [audioVersion("All tracks", "MP4", ["深夜ラジオ"], true)] },
  RJ99000003: { state: "archives", guess: null },
  RJ99000004: { state: "nothing", guess: null },
  // To read: a PDF beside the pages, only a PDF, and texts. The videos are for Watch.
  RJ99000015: { pdfs: ["画集.pdf"], guess: "manga" },
  RJ99000014: { pdfs: ["スケッチブック.pdf"], guess: "manga" },
  BJ99000001: { texts: ["あとがき.txt"], guess: "manga" },
  RJ99000016: { versions: [audioVersion("講座", "MP4", ["01 はじめに", "02 歩かせてみよう", "03 しあげ"], true), audioVersion("BGM", "MP3", ["テーマ曲"])], guess: "voice" },
  RJ99000017: { versions: [audioVersion("All tracks", "MP4", ["本編"], true)], guess: "video" },
  RJ99000018: { texts: ["readme.txt", "使い方.txt"], pdfs: ["manual.pdf"], guess: null },
  RJ99000093: { guess: null },
  RJ99000092: { versions: [audioVersion("mp3", "MP3", ["1 発車", "2 トンネル", "3 終点"])], images: ["表紙.jpg"] },
};
const looked = new Map<number, AudioInfo>();

function audio(installId: number): AudioInfo {
  let a = looked.get(installId);
  if (!a) {
    const w = works.find((x) => x.installs.some((i) => i.id === installId));
    const own = audios[w?.code ?? ""] ?? (w?.workType === "voice" ? { versions: [audioVersion("All tracks", "MP3", TRACKS)] } : null);
    a = {
      installId, revision: 1, state: own ? "ready" : "nothing", versions: [], version: 0, images: [], texts: [], pdfs: [],
      guess: own ? "voice" : games[w?.code ?? ""] ? "game" : null, ...structuredClone(own ?? {}),
    };
    if (!a.versions.length && a.state === "ready") a.state = "nothing";
    if (w?.code === "RJ99000001") a.versions[0].resume = { track: 2, positionMs: 760_000 };
    looked.set(installId, a);
  }
  return a;
}

// ── Pretend reading: one work per state ──
const bookVersion = (n: number, name: string, format: string, pages: number, size: [number, number] = [1400, 1980]): BookVersion => ({ n, name, format, pages, size, resume: null });
const books: Record<string, Partial<BookInfo>> = {
  BJ99000001: { versions: [bookVersion(0, "English", "JPG", 12), bookVersion(1, "日本語", "JPG", 12), bookVersion(2, "English / textless", "PNG · ZIP", 8), bookVersion(3, "おまけ", "JPG", 2)] },
  BJ99000002: { versions: [bookVersion(0, "All pages", "JPG · ZIP", 42)], finishedAt: "2026-12-18T20:00:00Z" },
  RJ99000010: { state: "archives", problems: [{ name: "RJ99000010.zip", text: "This archive is password-protected. OtakuBox can't open those: unpack it with your archive manager." }] },
  // Large, mixed shapes, and one damaged page.
  RJ99000012: { versions: [bookVersion(0, "背景", "JPG", 60, [6000, 4500])] },
  RJ99000013: { state: "archives" },
  RJ99000014: { state: "nothing" },
  RJ99000015: { versions: [bookVersion(0, "All pages", "JPG", 56, [4500, 6000])] },
  RJ99000093: { versions: [bookVersion(0, "RJ99000093", "JPG · ZIP", 5)] },
};
const opened = new Map<number, BookInfo>();
function bookOf(installId: number): BookInfo {
  let b = opened.get(installId);
  if (!b) {
    const w = works.find((x) => x.installs.some((i) => i.id === installId));
    b = {
      installId, revision: 1, state: books[w?.code ?? ""] ? "ready" : "nothing", versions: [], version: 0, problems: [],
      view: { layout: null, direction: null, fit: null, zoom: null, coverOffset: null }, finishedAt: null, ...structuredClone(books[w?.code ?? ""] ?? {}),
    };
    if (w?.code === "RJ99000015") b.versions[0].resume = 22;
    opened.set(installId, b);
  }
  return b;
}
/** Every seventh page is wide. */
const pageSize = (v: BookVersion, n: number): [number, number] => (n % 7 === 6 ? [v.size![1], v.size![0]] : v.size!);
const isBroken = (id: number, n: number) => works.find((w) => w.installs.some((i) => i.id === id))?.code === "RJ99000012" && n === 3;
/** An invented landscape, for the background pack: hills under a sky, one season after the other. */
function landscape(w: number, h: number, n: number): string {
  const [sky, low, far, near, tree] = [
    ["#8ec5e8", "#fde3ea", "#a9c9a4", "#6fa66b", "#f2a7c0"],
    ["#4a9fd8", "#d6f0f7", "#6fae7a", "#3f8a4e", "#2f6f3e"],
    ["#e8935a", "#fbe0a8", "#c98a4b", "#96592f", "#c2452d"],
    ["#7f92b5", "#e6ecf5", "#c5d2e3", "#f3f6fa", "#8fa3bd"],
  ][n % 4];
  const hill = (y: number, up: number, shift: number, colour: string) => {
    const at = Array.from({ length: 13 }, (_, i) => `${(i * 100) / 12},${y - up * Math.sin(i * 0.9 + shift + n) - (up / 2) * Math.sin(i * 0.4 + n)}`);
    return `<polygon points="0,75 ${at.join(" ")} 100,75" fill="${colour}"/>`;
  };
  const trees = Array.from({ length: 9 }, (_, i) => {
    const [x, y, r] = [(i * 37 + n * 13) % 100, 58 + ((i * 7 + n) % 12), 2.5 + ((i * 5) % 4) * 0.6];
    return `<rect x="${x - 0.4}" y="${y}" width="0.8" height="${r * 1.7}" fill="#5b4636"/><circle cx="${x}" cy="${y}" r="${r}" fill="${tree}"/><circle cx="${x + r * 0.6}" cy="${y + r * 0.4}" r="${r * 0.7}" fill="${tree}" opacity="0.8"/>`;
  }).join("");
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 100 75" preserveAspectRatio="none"><defs><linearGradient id="s" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="${sky}"/><stop offset="0.75" stop-color="${low}"/></linearGradient></defs><rect width="100" height="75" fill="url(#s)"/><circle cx="${22 + ((n * 17) % 55)}" cy="17" r="5" fill="#fffbe6" opacity="0.9"/>${hill(48, 7, 0, far)}${hill(60, 4, 2, near)}${trees}</svg>`;
  return `data:image/svg+xml,${encodeURIComponent(svg)}`;
}
function pagePicture(id: number, version: number, n: number): string {
  if (isBroken(id, n)) return "data:image/png;base64,AAAA";
  const v = bookOf(id).versions.find((x) => x.n === version)!;
  const [w, h] = pageSize(v, n);
  if (works.find((x) => x.installs.some((i) => i.id === id))?.code === "RJ99000012") return landscape(w, h, n);
  const hue = (n * 47 + version * 90) % 360;
  const text = (size: number, y: number, t: string) => `<text x="${w / 2}" y="${y}" font-size="${size}" text-anchor="middle" fill="hsl(${hue} 40% 25%)" font-family="sans-serif">${t}</text>`;
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}"><rect width="100%" height="100%" fill="hsl(${hue} 45% 82%)"/><rect x="4%" y="4%" width="92%" height="92%" fill="none" stroke="hsl(${hue} 40% 45%)" stroke-width="${w / 150}"/>${text(h / 4, h * 0.55, String(n + 1))}${text(h / 26, h * 0.7, v.name)}</svg>`;
  return `data:image/svg+xml,${encodeURIComponent(svg)}`;
}

/** What would have opened in the video player, for checks: `window.otakuboxWatched`. */
const watched: string[] = [];
if (typeof window !== "undefined") Object.assign(window, { otakuboxWatched: watched });

/** Versions picked by hand; the rest start with the title language, as in the backend. */
const picked = new Set<number>();
function startVersion(a: AudioInfo) {
  if (picked.has(a.installId)) return a.version;
  const saved = JSON.parse(localStorage.getItem(SETTINGS_KEY) ?? "{}") as Partial<Settings>;
  const wanted = saved.titleLanguage === "ja" ? ["Japanese", "English"] : ["English", "Japanese"];
  if (!a.versions.length || !a.versions.every((v) => /^(English|Japanese|Chinese|Korean)/.test(v.name))) return a.version;
  return Math.max(0, wanted.map((l) => a.versions.findIndex((v) => v.name === l)).find((n) => n >= 0) ?? 0);
}
const pickVersion = (id: number, v: number) => {
  picked.add(id);
  audio(id).version = v;
};
/** The player's position belongs to the version it plays, whatever is picked. */
function keepPosition() {
  const n = playing.now;
  if (n) audio(n.installId).versions[n.version].resume = n.index || n.positionMs ? { track: n.index, positionMs: n.positionMs } : null;
}
const lengthOf = (track: number) => 420 + track * 260;

/** `?mock&notice=<outputGone|outputChanged|slept>`: as if it had just paused by itself. `&noslow`: no plugin for slow videos. */
const params = typeof location !== "undefined" ? new URLSearchParams(location.search) : new URLSearchParams();
let playing: PlayerState = { now: null, volume: 0.8, speed: 1, loop: "off", slowVideos: !params.has("noslow") };
let onPlayer: (s: PlayerState) => void = () => {};

function play(change: Partial<NonNullable<PlayerState["now"]>> | null, more: Partial<PlayerState> = {}) {
  const now = change === null ? null : playing.now && { ...playing.now, ...change };
  if (now === null) keepPosition();
  playing = { ...playing, ...more, now };
  keepPosition();
  onPlayer(structuredClone(playing));
}

function goTo(index: number, positionMs = 0) {
  const n = playing.now;
  if (!n) return;
  const track = audio(n.installId).versions[n.version].tracks[index];
  if (track) play({ index, track: track.name, video: track.video, positionMs, lengthMs: lengthOf(index) * 1000, playing: true, notice: null });
}

if (typeof window !== "undefined")
  setInterval(() => {
    const n = playing.now;
    if (!n?.playing) return;
    const positionMs = n.positionMs + 500 * playing.speed;
    const sleepLeftS = n.sleepLeftS === null ? null : n.sleepLeftS - 0.5;
    if (sleepLeftS !== null && sleepLeftS <= 0) play({ playing: false, sleepLeftS: null, notice: "slept" });
    else if (positionMs < (n.lengthMs ?? 0)) play({ positionMs, sleepLeftS });
    else if (n.index + 1 < n.count) goTo(n.index + 1);
    else play({ playing: false, positionMs: 0, index: 0 });
  }, 500);

const picture = (text: string) => coverFor(text);

let roots = [{ id: 1, path: MOCK_LIBRARY_ROOT, lastScanAt: null as string | null }];
let report: ScanReport | null = null;
const root = MOCK_LIBRARY_ROOT;

/** What the pretend export file has, and what it would add now. `?mock&badfile`: exporting and importing fail. */
const IMPORTED = ["RJ99000301", "RJ99000302"];
function pretendImport() {
  const fresh = IMPORTED.filter((code) => !works.some((w) => w.code === code)).length;
  const more = (n: number) => (fresh ? n : 0);
  return { anything: fresh > 0, works: fresh, known: 5 + IMPORTED.length - fresh, details: 0, collections: 0, members: 0, playSessions: more(3), listenSessions: more(1), finished: 0, removed: 1, covers: 0, unfetched: fresh };
}

/** `?mock&account=<out|in|expired|nokeyring|login>`: how the DLsite login starts out. */
const accountParam = params.get("account") ?? "out";
let account: AccountStatus = {
  loggedIn: ["in", "expired", "nokeyring"].includes(accountParam),
  kept: accountParam === "nokeyring" ? "memory" : ["in", "expired"].includes(accountParam) ? "keyring" : null,
  keyringError: accountParam === "nokeyring" ? "the system keyring isn't available (pretend)" : null,
  loginOpen: accountParam === "login",
  running: false,
  expired: accountParam === "expired",
  lastSync: null,
  toReview: 0,
  message: accountParam === "login" ? "Can't reach DLsite: timed out. The login window stays open; press Check again to retry." : null,
};
let accountChanged: (s: AccountStatus) => void = () => {};
function setAccount(change: Partial<AccountStatus>) {
  account = { ...account, ...change };
  accountChanged(account);
}

/** `?mock&purchases`: as if a sync had run; some works of the library are bought too. `&lost`: the next sync takes a Play-only badge away. */
let purchases: PurchaseItem[] = [];
const toReview = () => purchases.filter((p) => !p.skipped && !works.some((w) => w.code === p.code)).length;
function pretendPurchases(): number {
  const item = (n: number, titleJa: string | null, titleEn: string | null, more: Partial<PurchaseItem> = {}): PurchaseItem => ({
    code: `RJ990009${String(n).padStart(2, "0")}`, titleJa, titleEn, circle: titleJa && "Demo Circle", circleEn: null, workType: titleJa ? "voice" : null,
    ageRating: titleJa ? "all" : null, bought: `2026-0${(n % 8) + 1}-14`, playOnly: false, skipped: false, ...more,
  });
  purchases = [
    item(1, "霧の停留所", "The Stop in the Mist"),
    item(2, "雪解けの手紙", null, { ageRating: "r18" }),
    item(3, null, null),
    item(4, null, null),
    item(5, "夜だけの漫画", "A Comic for the Night Only", { workType: "manga", playOnly: true }),
    item(6, "縦に読む星", "Stars Read Downwards", { workType: "manga", playOnly: true, ageRating: "r18" }),
    item(7, "前に外した作品", "Left Out Before", { skipped: true }),
  ];
  for (const w of works.filter((w) => w.installCount === 0).slice(0, 3)) Object.assign(w, { owned: true, dateBought: `2025-0${w.id % 9 || 9}-04T12:00:00.000000Z` });
  const only = works.find((w) => w.owned && w.workType !== "game");
  if (only) only.playOnly = true;
  return purchases.filter((p) => !p.skipped).length;
}
if (params.has("purchases")) {
  pretendPurchases();
  account = { ...account, loggedIn: true, kept: "keyring", toReview: toReview(), lastSync: { at: "2026-12-20T18:30:00Z", purchases: 12, new: 6, missing: 2, unsupported: 0, lostPlayOnly: params.has("lost") ? ["BJ99000090"] : [] } };
}

export const mockBackend: Backend = {
  async listWorks(query) {
    const shown = works
      .map(rekey)
      .filter((w) => !query.workType || w.workType === query.workType)
      .filter((w) => !query.ageRating || w.ageRating === query.ageRating)
      .filter((w) => query.collection === null || w.collections.includes(query.collection))
      .filter((w) => !query.circle || w.circleKey === (query.circle.startsWith("i:") ? query.circle : keyOf(query.circle)))
      .filter((w) => query.voiceActors.every((k) => w.voiceActorKeys.includes(keyOf(k))))
      .filter((w) => query.tags.every((k) => w.tagKeys.includes(keyOf(k))))
      .filter((w) => textMatches(query.search, [w.titleJa, w.titleEn, w.customTitle, w.code, ...[w.circle, ...w.voiceActors, ...w.tags].flatMap(spellings)]));
    const waiting = (w: WorkDetail) => w.owned && w.installCount === 0;
    return {
      works: shown.filter((w) => !query.ownedNotInstalled || waiting(w)).map(summary),
      counts: countByType(works), total: works.length, ownedNotInstalled: works.filter(waiting).length, hasPurchases: works.some((w) => w.owned) || purchases.length > 0,
      filters: { circle: query.circle ? spelled(query.circle) : null, voiceActors: query.voiceActors.map(spelled), tags: query.tags.map(spelled) },
    };
  },
  getWork: async (id) => structuredClone(rekey(find(id))),
  stats: async () => structuredClone(pretendStats()),
  listCollections: async () =>
    groups.map(({ id, name, codes }) => ({ id, name, count: works.filter((w) => codes.includes(w.code)).length })).sort((a, b) => a.name.localeCompare(b.name)),
  async createCollection(name, work) {
    const id = Math.max(0, ...groups.map((g) => g.id)) + 1;
    groups = [...groups, { id, name: groupName(name), codes: work === null ? [] : [find(work).code] }];
    return id;
  },
  async renameCollection(id, name) {
    const to = groupName(name, id);
    groups = groups.map((g) => (g.id === id ? { ...g, name: to } : g));
  },
  async deleteCollection(id) {
    groups = groups.filter((g) => g.id !== id);
  },
  async putInCollection(id, work, on) {
    const { code } = find(work);
    groups = groups.map((g) => (g.id === id ? { ...g, codes: [...g.codes.filter((c) => c !== code), ...(on ? [code] : [])] } : g));
  },
  previewCodes: async (text) => findCodes(text).map((code) => ({ code, inLibrary: works.some((w) => w.code === code) })),
  async addCodes(text) {
    const codes = findCodes(text).filter((c) => !works.some((w) => w.code === c));
    enqueue(codes.map(add).filter((w) => w.fetchState === "pending"));
    return codes.length;
  },
  async removeWork(id) {
    removed.set(find(id).code, find(id));
    works = works.filter((w) => w.id !== id);
  },
  async unlinkInstall(id) {
    for (const w of works) {
      w.installs = w.installs.filter((i) => i.id !== id);
      w.installCount = w.installs.length;
    }
  },
  async setDetails(id, d) {
    const w = find(id);
    const before = originals.get(id) ?? { circle: w.circle, circleEn: w.circleEn, voiceActors: w.voiceActors, tags: w.tags, tagsEn: w.tagsEn, workType: w.workType, typeKnown: w.typeKnown };
    originals.set(id, before);
    Object.assign(w, before, { custom: { ...d }, customTitle: d.title?.trim() || null });
    if (d.circle?.trim()) Object.assign(w, { circle: d.circle.trim(), circleEn: null });
    if (d.voiceActors.length) w.voiceActors = d.voiceActors;
    if (d.tags.length) Object.assign(w, { tags: d.tags, tagsEn: [] });
    if (d.workType) Object.assign(w, { workType: d.workType, typeKnown: true });
  },
  async pickCustomCover(id) {
    Object.assign(find(id), { cover: { localPath: coverFor("Picked image") }, hasCustomCover: true });
    return true;
  },
  async clearCustomCover(id) {
    Object.assign(find(id), { cover: null, hasCustomCover: false });
  },
  listRoots: async () => structuredClone(roots),
  async addRoot() {
    const id = Math.max(0, ...roots.map((r) => r.id)) + 1;
    roots.push({ id, path: `/mock/More works ${id}`, lastScanAt: null });
    return true;
  },
  async removeRoot(id) {
    roots = roots.filter((r) => r.id !== id);
  },
  async scanRoots() {
    for (const r of roots) r.lastScanAt = new Date().toISOString();
    report = {
      items: [
        { id: 0, root, path: "[Komorebi Audio] 新作 (RJ99000201)", codes: ["RJ99000201"], isFile: false, status: "new" },
        { id: 1, root, path: "Archives/RJ99000202.zip", codes: ["RJ99000202"], isFile: true, status: "new" },
        { id: 2, root, path: "RJ99000203 + RJ99000204 set", codes: ["RJ99000203", "RJ99000204"], isFile: false, status: "new" },
        { id: 3, root, path: "RJ99000004 copy", codes: ["RJ99000004"], isFile: false, status: "newFolder" },
        { id: 4, root, path: "RJ99000001", codes: ["RJ99000001"], isFile: false, status: "linked" },
        { id: 5, root, path: "Wallpapers", codes: [], isFile: false, status: "unmatched" },
        { id: 6, root, path: "Yoimachi Works/Old demo", codes: [], isFile: false, status: "unmatched" },
      ],
      errors: [],
      skipped: [`${root}/private (Permission denied)`],
      missing: 1,
    };
    return structuredClone(report);
  },
  async applyScan(choices) {
    let added = 0;
    const fresh: WorkDetail[] = [];
    for (const c of choices) {
      const [code] = findCodes(c.code);
      if (!code) throw `“${c.code}” isn't a product code.`;
      if (!works.some((w) => w.code === code)) added++;
      const w = add(code);
      w.installs.push({ id: Date.now() + c.id, workId: w.id, path: `${root}/${report?.items[c.id].path}`, missing: false });
      w.installCount = w.installs.length;
      if (w.fetchState === "pending") fresh.push(w);
    }
    enqueue(fresh);
    return { works: added, folders: choices.length };
  },
  refreshWork: async (id) => enqueue([find(id)]),
  refreshLibrary: async () => enqueue([...works]),
  resumeFetch: async () => enqueue(works.filter((w) => w.fetchState === "pending")),
  async stopFetch() {
    queue = [];
    send({ message: "Stopped." });
  },
  fetchStatus: async () => ({ ...status }),
  onFetchStatus: (cb) => void (onStatus = cb),
  onWorkChanged: (cb) => void (onChanged = cb),
  getSettings: async () => readSettings(),
  async exportInfo() {
    const bare = works.filter((w) => w.fetchState !== "ok" && !w.customTitle);
    return { works: works.length, onlyCode: bare.length, fromPurchases: bare.filter((w) => w.fromPurchases).length };
  },
  async exportLibrary() {
    if (params.has("badfile")) throw "The export failed, and no file was changed. No space left on device (pretend)";
    return "/home/demo/Documents/otakubox-2026-12-23.json";
  },
  async chooseImport() {
    if (params.has("badfile")) throw "That file can't be imported, and nothing was changed. RJ99000001: the date added isn't a date: “yesterday”.";
    return { id: 1, name: "otakubox-2026-12-01.json", exportedAt: "2026-12-01T12:00:00Z", report: pretendImport() };
  },
  async applyImport() {
    const report = pretendImport();
    for (const code of IMPORTED) Object.assign(add(code), { dateAdded: "2025-03-01T12:00:00Z" });
    enqueue(works.filter((w) => w.fetchState === "pending"));
    return { report, backup: "/home/demo/.local/share/otakubox/backups/otakubox-20261223-120000-preimport-v9.sqlite" };
  },
  async setSetting(key, value) {
    try {
      localStorage.setItem(SETTINGS_KEY, JSON.stringify({ ...readSettings(), [key]: value }));
    } catch {
      // Storage unavailable: the setting lasts for this session only.
    }
  },
  gameInfo: async (id) => structuredClone(game(id)),
  async selectInstall(id) {
    for (const w of works) if (w.installs.some((i) => i.id === id)) w.lastInstallId = id;
  },
  async chooseTarget(id, _revision, n) {
    const g = game(id);
    g.target = [...g.choices, ...g.installers].find((c) => c.n === n) ?? null;
    if (!g.target) return;
    const runner = g.target.windows ? "umu" : "native";
    Object.assign(g, { state: "ready", targetSaved: true, runner, defaultRunner: runner, chosenRunner: null, canInstall: g.target.windows, needsExec: [] });
  },
  async pickTarget(id) {
    const g = game(id);
    g.choices = [file(9, "picked/Start.exe"), ...g.choices.filter((c) => c.n !== 9)];
    Object.assign(g, { state: "ready", target: g.choices[0], targetSaved: true, runner: "umu", defaultRunner: "umu", canInstall: true, needsExec: [] });
    return true;
  },
  async saveLaunchSettings(id, s) {
    if (s.runner === "custom" && !s.customCommand.trim()) throw "The custom command is empty.";
    const { runner, ...rest } = s;
    const g = game(id);
    Object.assign(g, rest, { chosenRunner: runner, runner: runner ?? g.defaultRunner });
  },
  async makeExecutable(id) {
    game(id).needsExec = [];
  },
  play: async (id) => startJob(id, false),
  runInstaller: async (id) => startJob(id, true),
  async installRtp(id, rtp) {
    const g = game(id);
    const job = startJob(id, true);
    // Installed after 6 s; Wine writes it down 2 s later.
    setTimeout(() => (g.checkingRtps = true), 5900);
    setTimeout(() => {
      g.checkingRtps = false;
      g.missingRtps = g.missingRtps.filter((r) => r.id !== rtp);
      onGame(job.code);
    }, 8000);
    return job;
  },
  runningJobs: async () => jobs.map((j) => ({ ...j })),
  async stopJob(id, force) {
    update(id, { stopped: true });
    // A running game takes its time, so "Force close" can be seen.
    setTimeout(() => update(id, { ended: true }), force || jobs.find((j) => j.id === id)?.preparing ? 300 : 8000);
  },
  onJobChanged: (cb) => void (onJob = cb),
  onGameChanged: (cb) => void (onGame = cb),
  openLink: async (url) => void window.open(url, "_blank", "noopener"),
  openPrefix: async () => {},
  audioInfo: async (id) => structuredClone({ ...audio(id), version: startVersion(audio(id)) }),
  trackLengths: async (id, _r, v) => audio(id).versions[v].tracks.map((_, n) => lengthOf(n)),
  async chooseVersion(id, _r, v) {
    pickVersion(id, v);
  },
  async listen(id, _r, version, track, resume) {
    const w = works.find((x) => x.installs.some((i) => i.id === id));
    if (!w) throw "That folder isn't linked any more.";
    const a = audio(id);
    keepPosition();
    pickVersion(id, version);
    const positionMs = resume ? (a.versions[version].resume?.positionMs ?? 0) : 0;
    const notice = (params.get("notice") as "outputGone" | "outputChanged" | "slept" | null) ?? null;
    playing = {
      ...playing,
      now: {
        code: w.code, workId: w.id, installId: id, version, index: track, count: a.versions[version].tracks.length, title: w.customTitle ?? w.titleEn ?? w.titleJa,
        track: a.versions[version].tracks[track].name, artist: w.voiceActors.join(", "), cover: w.cover?.localPath ?? null, video: a.versions[version].tracks[track].video,
        playing: !notice, loading: false, positionMs, lengthMs: lengthOf(track) * 1000, lengthExact: true, sleepLeftS: null, sleepAtEnd: false, notice, error: null, guarded: true,
      },
    };
    onPlayer(structuredClone(playing));
  },
  playerState: async () => structuredClone(playing),
  async playerDo(a) {
    const n = playing.now;
    switch (a.do) {
      case "play": return play({ playing: true, notice: null });
      case "pause": return play({ playing: false });
      case "toggle": return play({ playing: !n?.playing, notice: null });
      case "next": return n ? goTo(n.index + 1) : undefined;
      case "previous": return n ? goTo(n.positionMs > 3000 ? n.index : Math.max(0, n.index - 1)) : undefined;
      case "jump": return goTo(a.n);
      case "seek": return play({ positionMs: a.ms });
      case "skip": return play({ positionMs: Math.max(0, (n?.positionMs ?? 0) + a.ms) });
      case "volume": return play({}, { volume: a.value });
      case "speed": return play({}, { speed: a.value });
      case "loop": return play({}, { loop: a.mode });
      case "sleepIn": return play({ sleepLeftS: a.minutes === null ? null : a.minutes * 60, sleepAtEnd: false });
      case "sleepAtEnd": return play({ sleepLeftS: null, sleepAtEnd: true });
      case "close": return play(null);
    }
  },
  onPlayerChanged: (cb) => void (onPlayer = cb),
  async watchVideo(id, _r, version, track) {
    pickVersion(id, version);
    watched.push(`${audio(id).versions[version].name} / ${audio(id).versions[version].tracks[track].name}`);
    play({ playing: false });
  },
  openPdf: async () => {},
  readText: async (_id, _r, n, encoding) => ({ text: `【トラック${n + 1}】\n\nいらっしゃいませ。今日も雨ですね。\nコーヒーを淹れますから、少しだけ待っていてください。\n\n（ページをめくる音）`, encoding: encoding ?? "shift_jis", cut: false }),
  workImage: (_id, _r, id) => picture(id),
  fileSuggestions: async (id) => ({
    titles: ["雨音喫茶"], artists: ["店員さん(CV:月見里そら)", "こもれび音声"], voiceActors: ["月見里そら"],
    covers: [{ id: "e0.0", name: "Inside 01 いらっしゃいませ" }, ...audio(id).images.map((name, n) => ({ id: `i${n}`, name }))],
  }),
  async useCover(id, _r, pic) {
    const w = works.find((x) => x.installs.some((i) => i.id === id));
    if (w) Object.assign(w, { cover: { localPath: picture(pic) }, hasCustomCover: true });
  },
  bookInfo: async (id) => structuredClone(bookOf(id)),
  async pageSizes(id, _r, version) {
    const v = bookOf(id).versions.find((x) => x.n === version)!;
    return Array.from({ length: v.pages }, (_, n): PageInfo => ({ name: `${String(n + 1).padStart(3, "0")}.jpg`, size: isBroken(id, n) ? null : pageSize(v, n) }));
  },
  pageProblem: async () => "This page is damaged.",
  pageImage: (id, _r, version, n) => pagePicture(id, version, n),
  async chooseBookVersion(id, _r, version) {
    const b = bookOf(id);
    b.version = b.versions.findIndex((v) => v.n === version);
  },
  async savePage(id, _r, version, n) {
    bookOf(id).versions.find((v) => v.n === version)!.resume = n || null;
  },
  async saveView(id, view) {
    for (const i of find(id).installs) bookOf(i.id).view = { ...view };
  },
  async setFinished(id, on) {
    const w = find(id);
    w.finished = on;
    w.finishedAt = on ? new Date().toISOString() : null;
    for (const i of w.installs) bookOf(i.id).finishedAt = on ? new Date().toISOString() : null;
  },
  openFolder: async () => {},
  setFullscreen: async (on) => void (on ? document.documentElement.requestFullscreen?.() : document.exitFullscreen?.())?.catch(() => {}),
  compatStatus: async () => [
    { id: "wine", name: "Wine", ok: true, detail: "wine-11.0 · /usr/bin/wine", fix: null, optional: false, link: null },
    { id: "umu", name: "umu-launcher (Proton)", ok: false, detail: "Not found", fix: "sudo install -m 755 umu/umu-run /usr/local/bin/umu-run", optional: false, link: "https://github.com/Open-Wine-Components/umu-launcher/releases" },
  ],
  listProtons: async () => [{ value: "GE-Proton", label: "GE-Proton (latest, downloaded by umu)" }, { value: "/mock/GE-Proton10-4", label: "GE-Proton10-4" }],
  accountStatus: async () => account,
  logIn: async () => setAccount({ loginOpen: true, message: null }),
  checkLogin: async () => setAccount({ loginOpen: false, loggedIn: true, kept: "keyring", expired: false, message: "Logged in." }),
  logOut: async () => setAccount({ loginOpen: false, loggedIn: false, kept: null, keyringError: null, expired: false, message: null }),
  async syncPurchases() {
    setAccount({ running: true, message: null });
    setTimeout(() => {
      const fresh = purchases.length ? 0 : pretendPurchases();
      const lostPlayOnly = params.has("lost") ? ["BJ99000090"] : [];
      setAccount({ running: false, lastSync: { at: new Date().toISOString(), purchases: 12, new: fresh, missing: 2, unsupported: 0, lostPlayOnly }, toReview: toReview() });
    }, 1500);
  },
  listPurchases: async () => purchases.filter((p) => !works.some((w) => w.code === p.code)),
  async addPurchases(codes, skip) {
    for (const p of purchases) if (skip.includes(p.code)) p.skipped = true;
    const added = purchases.filter((p) => codes.includes(p.code)).map((p) => {
      const w = add(p.code);
      const known = p.titleJa !== null;
      return Object.assign(w, { owned: true, dateBought: p.bought, playOnly: p.playOnly, fromPurchases: known, typeKnown: known, titleJa: p.titleJa ?? p.code, titleEn: p.titleEn, circle: p.circle ?? "", workType: p.workType ?? "other", ageRating: p.ageRating, cover: known ? { localPath: coverFor(p.titleEn ?? p.titleJa!) } : null, fetchState: "unavailable", fetchError: "Not available from DLsite (removed, or restricted in your region)." } satisfies Partial<WorkDetail>);
    });
    setAccount({ toReview: toReview() });
    return added.length;
  },
  onAccountChanged: (cb) => void (accountChanged = cb),
  appInfo: async () => ({ version: "0.1.0", dataDir: "(browser preview: no data folder)", devBuild: true }),
  appReady: async () => {},
};
