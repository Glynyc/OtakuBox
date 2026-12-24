<!--
  Opening a game: Play and everything around it. Looking at a work never starts anything; only
  Play and Run installer do. `children` (the folders) goes at the end of the scrolling part.
-->
<script lang="ts">
  import { untrack, type Snippet } from "svelte";
  import { api, errorText } from "../lib/api";
  import { clock } from "../lib/format";
  import { jobs } from "../lib/stores/jobs.svelte";
  import { ui } from "../lib/stores/ui.svelte";
  import type { FileChoice, GameInfo, WorkDetail } from "../lib/types";
  import Icon from "./Icon.svelte";
  import LaunchSettings from "./LaunchSettings.svelte";

  const RTP_PAGE = "https://www.rpgmakerweb.com/run-time-package";

  let { work, children }: { work: WorkDetail; children: Snippet } = $props();

  const available = $derived(work.installs.filter((i) => !i.missing));
  let picked = $state<number | null>(untrack(() => work.lastInstallId));
  const install = $derived(available.find((i) => i.id === picked) ?? available[0] ?? null);

  let info = $state<GameInfo | null>(null);
  let error = $state("");
  let busy = $state(false);
  /** Which list is open below the button. */
  let open = $state<"files" | "installers" | "settings" | null>(null);

  const job = $derived(jobs.get(work.code));
  const failure = $derived(jobs.failures.get(work.code) ?? null);
  const installId = $derived(install?.id ?? null);
  const fresh = $derived(info?.choices.filter((c) => c.new) ?? []);
  const canPlay = $derived(!!info && (info.target ? !info.targetMissing : info.runner === "custom"));

  async function load(id: number | null = installId) {
    if (id === null) return void (info = null);
    try {
      const i = await api.gameInfo(id);
      if (id !== installId) return;
      info = i;
      error = "";
    } catch (e) {
      if (id === installId) error = errorText(e);
    }
  }

  $effect(() => {
    const id = installId;
    untrack(() => {
      info = null;
      open = null;
      void load(id);
    });
  });
  // A game or installer ended: new playtime, or new programs.
  $effect(() => {
    const { code } = jobs.updated;
    untrack(() => {
      if (code === work.code) void load();
    });
  });

  /** Runs an action, then looks again: the file list may have changed. */
  async function act(f: () => Promise<unknown>) {
    if (busy) return;
    busy = true;
    try {
      await f();
      error = "";
    } catch (e) {
      ui.toast(errorText(e), "error", 12_000);
    } finally {
      await load();
      busy = false;
    }
  }

  const play = () => act(async () => info && jobs.changed(await api.play(info.installId, info.revision, info.target?.n ?? null)));

  const choose = (c: FileChoice) =>
    act(async () => {
      if (!info) return;
      await api.chooseTarget(info.installId, info.revision, c.n);
      open = null;
    });

  const pick = () =>
    act(async () => {
      if (info && (await api.pickTarget(info.installId))) open = null;
    });

  const runInstaller = (n: number | null) =>
    act(async () => {
      if (!info) return;
      const j = await api.runInstaller(info.installId, info.revision, n);
      if (j) {
        jobs.changed(j);
        open = null;
      }
    });

  const installRtp = (id: string) =>
    act(async () => {
      if (!info) return;
      const j = await api.installRtp(info.installId, id);
      if (j) jobs.changed(j);
    });

  /** In the system browser, never inside the app's webview. */
  function openRtpPage() {
    api.openLink(RTP_PAGE).catch((e) => ui.toast(errorText(e), "error"));
  }

  const fix = () =>
    act(async () => {
      if (!info) return;
      await api.makeExecutable(info.installId, info.revision);
      ui.toast("Done. You can press Play now.");
    });

  const openPrefix = () => act(async () => info && (await api.openPrefix(info.installId)));

  function select(id: number) {
    picked = id;
    api.selectInstall(id).catch((e) => ui.toast(errorText(e), "error"));
  }
  const toggle = (what: typeof open) => (open = open === what ? null : what);
</script>

{#snippet fileList(files: FileChoice[], onpick: (c: FileChoice) => void)}
  {#each files as c (c.n)}
    <button class={["file", { current: c.n === info?.target?.n }]} disabled={busy} onclick={() => onpick(c)} title={c.name}>
      <span class="name mono">{c.name}</span>
      <span class="tag">{c.new ? "New" : c.installed ? "Installed" : c.windows ? "Windows" : "Linux"}</span>
    </button>
  {/each}
{/snippet}

<div class="game" data-testid="game-panel">
  {#if available.length > 1}
    <label class="which">
      <span>Folder</span>
      <select class="input" value={installId} disabled={!!job} onchange={(e) => select(Number(e.currentTarget.value))}>
        {#each available as i (i.id)}<option value={i.id}>{i.path.split("/").pop()}</option>{/each}
      </select>
    </label>
  {/if}

  <!-- The main button, or what's in its place -->
  {#if job}
    <div class="status" data-testid="job-status">
      {#if job.preparing}
        <span class="spinner"></span>
        <div>
          <strong>
            {job.stopped ? "Stopping…" : job.tool ? `Preparing ${job.tool}, the first launch can take several minutes` : "Starting…"}
          </strong>
          {#if job.tool && !job.stopped && !job.installer}<p class="hint">This doesn't count as playtime.</p>{/if}
        </div>
      {:else}
        <span class="dot"></span>
        <div>
          <strong>{job.stopped ? "Closing…" : job.installer ? "Installer running" : `Playing · ${clock(jobs.elapsed(work.code))}`}</strong>
          {#if job.stopped}<p class="hint">It may be asking you something in its own window.</p>{/if}
        </div>
      {/if}
      <button class="btn stop" disabled={job.stopped && !jobs.canForce(work.code)} onclick={() => jobs.stop(job, job.stopped)} data-testid="stop">
        <Icon name="stop" size={15} />
        {jobs.canForce(work.code) ? "Force close" : "Stop"}
      </button>
    </div>
    {#if jobs.canForce(work.code)}<p class="hint">Force close ends it at once; unsaved progress is lost.</p>{/if}
  {:else if !install}
    <button class="btn primary big" disabled data-testid="open-button"><Icon name="play" size={20} /> Play</button>
  {:else if !info}
    <button class="btn primary big" disabled data-testid="open-button"><Icon name="play" size={20} /> Play</button>
    <p class="hint">{error || "Looking for the game…"}</p>
  {:else if info.state === "archives" && !canPlay}
    <div class="box" data-testid="needs-unpacking">
      <strong>Needs unpacking</strong>
      <p>
        This folder only has archives in it. Unpack them with your archive manager, then press Look again. OtakuBox doesn't
        change your library folders, so it can't do this for you.
      </p>
    </div>
  {:else if info.state === "missing"}
    <div class="box"><strong>Not found</strong><p>This folder isn't there right now. Is its drive connected?</p></div>
  {:else if info.state === "installer" && !canPlay}
    {#if fresh.length}
      <div class="box" data-testid="pick-installed">
        <strong>Which one is the game?</strong>
        <p>The installer added these programs. Nothing starts until you press Play.</p>
        {@render fileList(fresh, choose)}
      </div>
    {:else}
      <button
        class="btn primary big"
        disabled={busy}
        onclick={() => (info!.installers.length === 1 ? runInstaller(info!.installers[0].n) : toggle("installers"))}
        data-testid="run-installer-main"
      >
        Run installer
      </button>
      <p class="hint">This work has to be installed first. It goes into its own Wine prefix, not into your library folder.</p>
    {/if}
  {:else if info.noexec}
    <div class="box" data-testid="noexec">
      <strong>Can't run from this drive</strong>
      <p>
        The drive is set up not to run programs ("noexec").
        {info.choices.some((c) => c.windows) ? "Choose the Windows version with Change… instead." : ""}
      </p>
    </div>
  {:else if info.needsExec.length && canPlay}
    <div class="box" data-testid="needs-exec">
      <strong>Permission needed</strong>
      <p>
        {info.needsExec.length === 1 ? "This file isn't" : "These files aren't"} marked as executable, so Linux won't start
        {info.needsExec.length === 1 ? "it" : "them"}. OtakuBox can add only that permission, to only
        {info.needsExec.length === 1 ? "this file" : "these files"}:
      </p>
      <ul>{#each info.needsExec as f (f)}<li class="mono">{f}</li>{/each}</ul>
      <button class="btn primary" disabled={busy} onclick={fix} data-testid="make-executable">Make executable</button>
    </div>
  {:else}
    <button class="btn primary big" disabled={busy || !canPlay} onclick={play} data-testid="open-button">
      <Icon name="play" size={20} /> Play
    </button>
    {#if !canPlay}
      <p class="hint">{info.targetMissing ? "The launch file isn't there any more." : "No launch file found. Choose it below."}</p>
    {/if}
  {/if}

  <div class="scroll">
    {#if failure && !job}
      <div class="box failure" data-testid="failure">
        <strong>{failure.split("\n")[0]}</strong>
        {#if failure.includes("\n")}<pre>{failure.split("\n").slice(1).join("\n").trim()}</pre>{/if}
      </div>
    {/if}

    {#if info?.missingRtps.length && !job}
      <div class="box rtp" data-testid="missing-rtp">
        {#if info.checkingRtps}
          <strong>Checking what the installer added…</strong>
        {:else}
          {#each info.missingRtps as r (r.id)}
            <strong>This game may need the {r.label} RTP</strong>
            <p>
              Without it, some games close right away.
              {#if r.setup === "gone"}
                The setup file you used last time isn't there any more, so choose it again.
              {:else if r.setup === "none"}
                Download and unpack it yourself, then choose its setup file. OtakuBox remembers it for the next game.
              {/if}
            </p>
            <div class="row">
              <button class="btn small" disabled={busy} onclick={() => installRtp(r.id)} data-testid="install-rtp">
                {r.setup === "ready" ? `Install ${r.label} RTP` : "Choose RTP setup…"}
              </button>
              <button class="link" onclick={openRtpPage} title={RTP_PAGE}>RTP download page <Icon name="external" size={13} /></button>
            </div>
          {/each}
        {/if}
      </div>
    {/if}

    {#if info && info.state !== "missing"}
      {#if info.target}
        <div class="target">
          <div class="grow">
            <h3>{info.targetSaved ? "Launch file" : "Suggested launch file"}</h3>
            <div class="mono file-name" data-testid="target">{info.target.name}</div>
          </div>
          <button class="btn small" disabled={!!job} onclick={() => toggle("files")} data-testid="change">Change…</button>
        </div>
      {/if}
      <div class="row">
        {#if !info.target}
          <button class="btn small" disabled={!!job} onclick={() => (info!.choices.length ? toggle("files") : pick())}>Choose file…</button>
        {/if}
        {#if info.canInstall}
          <button class="btn small" disabled={!!job} onclick={() => toggle("installers")} data-testid="run-installer">Run installer…</button>
        {/if}
        <button class="btn small" disabled={!!job || busy} onclick={() => load()}>Look again</button>
      </div>

      {#if open === "files" && !job}
        <div class="list" data-testid="file-list">
          {@render fileList(info.choices, choose)}
          <button class="file" disabled={busy} onclick={pick}>Choose another file…</button>
        </div>
      {:else if open === "installers" && !job}
        <div class="list" data-testid="installer-list">
          <p class="hint">
            Runs in this work's own Wine prefix, for example to add the RPG Maker RTP.
            {info.target ? "The launch file stays as it is." : ""}
          </p>
          {@render fileList(info.installers, (c) => runInstaller(c.n))}
          <button class="file" disabled={busy} onclick={() => runInstaller(null)}>Choose an installer from anywhere…</button>
        </div>
      {/if}

      {#if info.target || info.state === "nothing"}
        <button class="section" aria-expanded={open === "settings"} onclick={() => toggle("settings")} data-testid="launch-settings-toggle">
          <span class={["chev", { up: open === "settings" }]}><Icon name="chevron" size={14} /></span> Launch settings
        </button>
        {#if open === "settings"}
          <LaunchSettings {info} onsaved={() => load()} />
          {#if info.prefixBy}
            <button class="btn small prefix" onclick={openPrefix}>Open prefix folder</button>
          {/if}
        {/if}
      {/if}
    {/if}

    <div class="rest">{@render children()}</div>
  </div>
</div>

<style>
  .game {
    display: flex;
    flex-direction: column;
    min-height: 0;
    height: 100%;
    padding: 22px;
  }
  .which {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-bottom: 12px;
    color: var(--muted);
    font-size: 12.5px;
  }
  select {
    flex: 1;
    min-width: 0;
  }
  .big {
    flex: none;
    height: 52px;
    font-size: 17px;
    letter-spacing: 0.02em;
  }
  .hint {
    margin: 10px 0 0;
  }
  .status {
    display: flex;
    align-items: center;
    gap: 14px;
    min-height: 52px;
    padding: 10px 14px;
    border-radius: 12px;
    border: 1px solid var(--border-strong);
    background: rgba(10, 14, 22, 0.35);
  }
  .status > div {
    flex: 1;
    min-width: 0;
  }
  .status strong {
    color: var(--text-strong);
    font-variant-numeric: tabular-nums;
  }
  .status .hint {
    margin: 3px 0 0;
  }
  .stop {
    flex: none;
  }
  .dot,
  .spinner {
    flex: none;
    width: 12px;
    height: 12px;
    border-radius: 50%;
  }
  .dot {
    background: #7ddc9a;
  }
  .spinner {
    border: 2px solid var(--border-strong);
    border-top-color: var(--accent-strong);
    animation: spin 0.9s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .spinner {
      animation: none;
    }
  }
  .box {
    flex: none;
    max-height: 60%;
    overflow-y: auto;
    padding: 14px;
    border-radius: 12px;
    border: 1px solid var(--border-strong);
    background: rgba(10, 14, 22, 0.35);
    line-height: 1.5;
  }
  .box strong {
    color: var(--text-strong);
  }
  .box p {
    margin: 6px 0 10px;
  }
  .box p:last-child {
    margin-bottom: 0;
  }
  .box ul {
    margin: 0 0 12px;
    padding-left: 18px;
    word-break: break-all;
  }
  .failure {
    max-height: none;
    margin-bottom: 16px;
    border-color: rgba(255, 140, 140, 0.4);
  }
  .rtp {
    max-height: none;
    margin-bottom: 16px;
  }
  .rtp .row + strong {
    display: block;
    margin-top: 14px;
  }
  .link {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 0 4px;
    border: none;
    background: none;
    color: var(--accent-strong);
    font-size: 13px;
  }
  .link:hover {
    text-decoration: underline;
  }
  .failure strong {
    color: #ffb4b4;
  }
  pre {
    margin: 8px 0 0;
    max-height: 140px;
    overflow: auto;
    font-size: 11.5px;
    white-space: pre-wrap;
    word-break: break-word;
    user-select: text;
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    margin-top: 18px;
    padding-top: 16px;
    border-top: 1px solid var(--border);
  }
  h3 {
    margin: 0 0 4px;
    color: var(--muted);
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.08em;
  }
  .target {
    display: flex;
    align-items: center;
    gap: 12px;
    margin-bottom: 10px;
  }
  .grow {
    flex: 1;
    min-width: 0;
  }
  .file-name {
    word-break: break-all;
    color: var(--text-strong);
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .list {
    margin-top: 10px;
  }
  .list .hint {
    margin: 0 0 8px;
  }
  .file {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    margin-bottom: 4px;
    padding: 7px 10px;
    border-radius: 8px;
    border: 1px solid var(--border);
    background: rgba(10, 14, 22, 0.35);
    color: var(--text);
    text-align: left;
  }
  .file:hover:not(:disabled) {
    border-color: var(--border-strong);
    color: var(--text-strong);
  }
  .file.current {
    border-color: var(--accent);
  }
  .name {
    flex: 1;
    min-width: 0;
    word-break: break-all;
  }
  .tag {
    flex: none;
    color: var(--muted);
    font-size: 11.5px;
  }
  .section {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 14px;
    padding: 0;
    border: none;
    background: none;
    color: var(--accent-strong);
    font-size: 13px;
  }
  .chev {
    display: inline-flex;
    transform: rotate(-90deg);
  }
  .chev.up {
    transform: none;
  }
  .prefix {
    margin-top: 10px;
  }
  .rest {
    margin-top: 20px;
    padding-top: 16px;
    border-top: 1px solid var(--border);
  }
</style>
