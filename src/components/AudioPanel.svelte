<!--
  Opening a work to listen to. Listen shows the tracks and plays nothing yet. A work with only
  videos offers Watch first, which shows the same list unless there's just one video. `children` (the folders) goes at the end of the scrolling part.
-->
<script lang="ts">
  import type { Snippet } from "svelte";
  import { api, errorText } from "../lib/api";
  import { clock } from "../lib/format";
  import { onlyVideo, videoHint } from "../lib/listen";
  import { player } from "../lib/stores/player.svelte";
  import { ui } from "../lib/stores/ui.svelte";
  import type { AudioInfo, ListMode, WorkDetail } from "../lib/types";
  import Icon from "./Icon.svelte";

  let {
    work,
    audio,
    installId,
    list,
    onlist,
    oninstall,
    onlook,
    children,
  }: {
    work: WorkDetail;
    audio: AudioInfo | null;
    installId: number | null;
    list: ListMode | null;
    onlist: (m: ListMode) => void;
    oninstall: (id: number) => void;
    onlook: () => Promise<void>;
    children: Snippet;
  } = $props();

  const available = $derived(work.installs.filter((i) => !i.missing));
  const onlyVideos = $derived(!!audio?.versions.length && audio.versions.every((v) => v.video));
  /** A video work leads with Watch, also when it has sound files too. */
  const watchFirst = $derived(onlyVideos || (work.workType === "video" && !!audio?.versions.some((v) => v.video)));
  const chosen = $derived(audio?.versions[audio.version] ?? null);
  const resume = $derived(chosen?.resume ?? null);
  const here = $derived(player.now?.installId === audio?.installId && player.now?.version === audio?.version);

  async function watch() {
    if (!audio) return;
    const only = onlyVideo(audio.versions);
    if (!only) return onlist("watch");
    try {
      await api.watchVideo(audio.installId, audio.revision, only.version, only.track);
      ui.toast("Opening in your video player…");
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  }
</script>

<div class="audio" data-testid="audio-panel">
  {#if available.length > 1}
    <label class="which">
      <span>Folder</span>
      <select class="input" value={installId} onchange={(e) => oninstall(Number(e.currentTarget.value))}>
        {#each available as i (i.id)}<option value={i.id}>{i.path.split("/").pop()}</option>{/each}
      </select>
    </label>
  {/if}

  {#if installId === null || !audio}
    <button class="btn primary big" disabled data-testid="open-button">
      {#if work.workType === "video"}<Icon name="film" size={20} /> Watch{:else}<Icon name="headphones" size={20} /> Listen{/if}
    </button>
    {#if installId !== null}<p class="hint">Looking for {work.workType === "video" ? "videos" : "tracks"}…</p>{/if}
  {:else if audio.state === "archives"}
    <div class="box" data-testid="needs-unpacking">
      <strong>Needs unpacking</strong>
      <p>
        This folder only has archives in it. Unpack them with your archive manager, then press Look again. OtakuBox doesn't
        change your library folders, so it can't do this for you.
      </p>
    </div>
  {:else if audio.state === "missing"}
    <div class="box"><strong>Not found</strong><p>This folder isn't there right now. Is its drive connected?</p></div>
  {:else if audio.state === "nothing"}
    <div class="box"><strong>Nothing to play</strong><p>No audio or video files were found in this folder.</p></div>
  {:else if watchFirst}
    <button class="btn primary big" disabled={list === "watch"} onclick={watch} data-testid="watch"><Icon name="film" size={20} /> Watch</button>
    <button class="btn second" disabled={list === "listen"} onclick={() => onlist("listen")} data-testid="open-button"><Icon name="headphones" size={16} /> Listen</button>
    <p class="hint" data-testid="open-hint">{videoHint(audio.versions, list)}</p>
  {:else}
    <button class="btn primary big" disabled={!!list} onclick={() => onlist("listen")} data-testid="open-button">
      <Icon name="headphones" size={20} /> Listen
    </button>
    <p class="hint">
      {list ? "Pick a track on the left." : "Shows the tracks. Nothing plays until you pick one."}
    </p>
  {/if}

  <div class="scroll">
    {#if audio && audio.state !== "missing"}
      {#if chosen}
        <h3>{audio.versions.length === 1 ? "Tracks" : `Version (${audio.versions.length} to choose from)`}</h3>
        <p class="line">{chosen.name} <span class="muted">· {chosen.format} · {chosen.tracks.length} track{chosen.tracks.length === 1 ? "" : "s"}</span></p>
      {/if}
      {#if resume && !here}
        <h3>Stopped at</h3>
        <p class="line" data-testid="stopped-at">
          {chosen!.tracks[resume.track].name} <span class="muted">· {clock(resume.positionMs / 1000)}</span>
        </p>
      {/if}
      <button class="btn small" onclick={() => onlook()}>Look again</button>
    {/if}
    <div class="rest">{@render children()}</div>
  </div>
</div>

<style>
  .audio {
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
  .second {
    flex: none;
    margin-top: 10px;
  }
  .hint {
    margin: 10px 0 0;
  }
  .box {
    flex: none;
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
    margin: 6px 0 0;
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    margin-top: 20px;
    padding-top: 18px;
    border-top: 1px solid var(--border);
  }
  h3 {
    margin: 0 0 6px;
    color: var(--muted);
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.08em;
  }
  .line {
    margin: 0 0 14px;
    overflow-wrap: anywhere;
  }
  .muted {
    color: var(--muted);
  }
  .rest {
    margin-top: 22px;
  }
</style>
