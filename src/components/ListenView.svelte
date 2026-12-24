<!-- A work's versions and tracks, and the pictures and texts that come with it. -->
<script lang="ts">
  import { api, errorText } from "../lib/api";
  import { coverBlur } from "../lib/blur";
  import { clock } from "../lib/format";
  import { portal } from "../lib/portal";
  import { clickMode } from "../lib/listen";
  import { player } from "../lib/stores/player.svelte";
  import { settings } from "../lib/stores/settings.svelte";
  import { ui } from "../lib/stores/ui.svelte";
  import type { AudioInfo, ListMode, WorkDetail } from "../lib/types";
  import Icon from "./Icon.svelte";
  import TextFiles from "./TextFiles.svelte";

  let {
    work,
    audio,
    mode,
    onmode,
    onchoose,
    onback,
    onreload,
  }: {
    work: WorkDetail;
    audio: AudioInfo;
    mode: ListMode;
    onmode: (m: ListMode) => void;
    /** Saves the version. The popup owns it, so its right side always shows the same one. */
    onchoose: (version: number) => void;
    onback: () => void;
    onreload: () => Promise<void>;
  } = $props();

  const now = $derived(player.now?.installId === audio.installId ? player.now : null);
  // Always the chosen version, also while another one is playing.
  const at = $derived(audio.version);
  const version = $derived(audio.versions[at]);
  const hasVideo = $derived(version.tracks.some((t) => t.video));
  /** What a click does, for the version shown. */
  const watching = $derived(hasVideo && mode === "watch");
  const resume = $derived(watching || now?.version === at ? null : version.resume);
  let tab = $state<"tracks" | "images" | "texts">("tracks");

  let lengths = $state<(number | null)[]>([]);
  $effect(() => {
    const [install, revision, v] = [audio.installId, audio.revision, at];
    lengths = [];
    api
      .trackLengths(install, revision, v)
      .then((l) => {
        if (install === audio.installId && revision === audio.revision && v === at) lengths = l;
      })
      .catch(() => {}); // the list works without them
  });
  const total = $derived(lengths.length && lengths.every((l) => l !== null) ? lengths.reduce((a, b) => a! + b!, 0) : null);

  async function run(f: () => Promise<unknown>) {
    try {
      await f();
    } catch (e) {
      ui.toast(errorText(e), "error");
      await onreload(); // the list may be out of date
    }
  }

  const isCurrent = (track: number) => now?.version === at && now.index === track;
  function press(track: number) {
    if (clickMode(mode, version.tracks[track]) === "watch") void watch(track);
    else if (isCurrent(track)) player.do({ do: "toggle" });
    else void player.listen(audio.installId, audio.revision, at, track);
  }
  function goOn() {
    if (resume) void player.listen(audio.installId, audio.revision, at, resume.track, true);
  }
  const watch = (track: number) =>
    run(async () => {
      await api.watchVideo(audio.installId, audio.revision, at, track);
      ui.toast("Opening in your video player…");
    });

  // ── Pictures and texts ──
  let picture = $state<number | null>(null);
  let reveal = $state(false);
  const blurred = $derived(!!coverBlur(work.ageRating, settings.blurAdultCovers) && !reveal);
  const src = (n: number) => api.workImage(audio.installId, audio.revision, `i${n}`);

  function onkeydown(e: KeyboardEvent) {
    if (picture === null) return;
    const step = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
    if (e.key === "Escape") picture = null;
    else if (step) picture = Math.min(audio.images.length - 1, Math.max(0, picture + step));
    else return;
    e.preventDefault();
    e.stopImmediatePropagation(); // Escape closes only the picture, not the popup
  }
</script>

<svelte:window onkeydowncapture={onkeydown} />

<div class="listen" data-testid="listen-view">
  <div class="top">
    <button class="btn small" onclick={onback} data-testid="back"><Icon name="left" size={14} /> Details</button>
    <div class="tabs" role="tablist">
      <button role="tab" aria-selected={tab === "tracks"} onclick={() => (tab = "tracks")}>Tracks</button>
      {#if audio.images.length}
        <button role="tab" aria-selected={tab === "images"} onclick={() => (tab = "images")}>Images <span>{audio.images.length}</span></button>
      {/if}
      {#if audio.texts.length + audio.pdfs.length}
        <button role="tab" aria-selected={tab === "texts"} onclick={() => (tab = "texts")}>Texts <span>{audio.texts.length + audio.pdfs.length}</span></button>
      {/if}
    </div>
  </div>

  {#if tab === "tracks"}
    {#if resume}
      <div class="resume" data-testid="resume">
        <div class="grow">
          <div class="muted small">You stopped at</div>
          <div class="name">{version.tracks[resume.track].name} <span class="muted">· {clock(resume.positionMs / 1000)}</span></div>
        </div>
        <button class="btn primary" onclick={goOn}><Icon name="play" size={14} /> Resume</button>
        <button class="btn" onclick={() => player.listen(audio.installId, audio.revision, at, 0)}>Start over</button>
      </div>
    {/if}

    {#if audio.versions.length > 1}
      <div class="versions" role="radiogroup" aria-label="Version" data-testid="versions">
        {#each audio.versions as v, i (i)}
          <button role="radio" aria-checked={i === at} class={["version", { on: i === at }]} onclick={() => onchoose(i)}>
            {#if v.video}<Icon name="film" size={13} />{/if}{v.name} <span>{v.format}</span>
          </button>
        {/each}
      </div>
    {/if}

    {#if hasVideo}
      <div class="mode" data-testid="mode">
        <div class="switch" role="radiogroup" aria-label="What a click does">
          <button role="radio" aria-checked={watching} onclick={() => onmode("watch")}><Icon name="film" size={14} /> Watch</button>
          <button role="radio" aria-checked={!watching} onclick={() => onmode("listen")}><Icon name="headphones" size={14} /> Listen</button>
        </div>
        <span class="muted small">{watching ? "A click opens the video in your video player." : "A click plays only the sound, here."}</span>
      </div>
    {/if}

    <ol data-testid="tracks">
      {#each version.tracks as t, i (i)}
        {const opens = $derived(clickMode(mode, t) === "watch")}
        <li class={{ current: isCurrent(i) && !opens }}>
          <button class="track" onclick={() => press(i)} aria-label={`${opens ? "Watch" : isCurrent(i) && now?.playing ? "Pause" : "Play"} ${t.name}`}>
            <span class="n">
              {#if opens}<Icon name="film" size={14} />{:else if isCurrent(i)}<Icon name={now?.playing ? "pause" : "play"} size={14} />{:else}{i + 1}{/if}
            </span>
            <span class="name">{t.name}</span>
            <span class="len">{lengths[i] != null ? clock(lengths[i]!) : ""}</span>
          </button>
        </li>
      {/each}
    </ol>
    <p class="hint">
      {version.tracks.length} track{version.tracks.length === 1 ? "" : "s"}{total ? ` · ${clock(total)}` : ""}
    </p>
    {#if player.now && !player.now.guarded}
      <p class="hint">
        OtakuBox can't watch your audio outputs, so it won't pause when headphones are unplugged. To fix it: <code>sudo dnf install pulseaudio-utils</code>
      </p>
    {/if}
  {:else if tab === "images"}
    {#if blurred}<button class="btn small show" onclick={() => (reveal = true)}>Show images</button>{/if}
    <div class="images">
      {#each audio.images as name, n (n)}
        <button class="image" onclick={() => (picture = n)} title={name}>
          <span class="pic"><img class={{ blurred }} src={src(n)} alt={name} loading="lazy" /></span>
          <span class="caption">{name}</span>
        </button>
      {/each}
    </div>
  {:else}
    <TextFiles {audio} {onreload} />
  {/if}
</div>

{#if picture !== null}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="viewer" {@attach (node) => portal(node).destroy} onclick={() => (picture = null)} data-testid="picture">
    <img class={{ blurred }} src={src(picture)} alt={audio.images[picture]} />
    <div class="bar">
      {audio.images[picture]} · {picture + 1} of {audio.images.length}
      <button class="btn small">Close</button>
    </div>
  </div>
{/if}

<style>
  .top {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 14px;
    margin-bottom: 16px;
  }
  .tabs {
    display: flex;
    gap: 4px;
  }
  .tabs button {
    height: 30px;
    padding: 0 12px;
    border: none;
    border-radius: 8px;
    background: none;
    color: var(--muted);
    font-weight: 600;
  }
  .tabs button[aria-selected="true"] {
    background: rgba(255, 255, 255, 0.09);
    color: var(--text-strong);
  }
  .tabs span,
  .version span,
  .muted {
    color: var(--muted);
    font-weight: 400;
  }
  .small {
    font-size: 12px;
  }
  .resume {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin-bottom: 14px;
    padding: 12px 14px;
    border-radius: 10px;
    border: 1px solid var(--border-strong);
    background: rgba(111, 139, 179, 0.16);
  }
  .grow {
    flex: 1;
    min-width: 160px;
  }
  .name {
    overflow-wrap: anywhere;
  }
  .versions {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-bottom: 14px;
  }
  .version {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 30px;
    padding: 4px 12px;
    border-radius: 999px;
    border: 1px solid var(--border-strong);
    background: rgba(255, 255, 255, 0.04);
    text-align: left;
  }
  .version.on {
    border-color: var(--accent-strong);
    background: rgba(111, 139, 179, 0.35);
    color: var(--text-strong);
  }
  .version.on span {
    color: var(--text);
  }
  .mode {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px;
    margin-bottom: 10px;
  }
  .switch {
    display: flex;
    padding: 3px;
    border-radius: 9px;
    border: 1px solid var(--border-strong);
    background: rgba(10, 14, 22, 0.35);
  }
  .switch button {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 28px;
    padding: 0 12px;
    border: none;
    border-radius: 6px;
    background: none;
    color: var(--muted);
    font-weight: 600;
  }
  .switch button[aria-checked="true"] {
    background: var(--accent);
    color: var(--text-strong);
  }
  ol {
    margin: 0 0 10px;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    align-items: center;
    gap: 8px;
    border-bottom: 1px solid var(--border);
  }
  .track {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
    min-height: 42px;
    padding: 8px 10px;
    border: none;
    border-radius: 8px;
    background: none;
    text-align: left;
  }
  .track:hover {
    background: rgba(255, 255, 255, 0.06);
  }
  .current .track {
    background: rgba(111, 139, 179, 0.22);
    color: var(--text-strong);
  }
  .n {
    flex: none;
    width: 22px;
    color: var(--muted);
    text-align: right;
  }
  .current .n {
    color: var(--accent-strong);
  }
  .track .name {
    flex: 1;
    min-width: 0;
  }
  .len {
    flex: none;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .show {
    margin-bottom: 12px;
  }
  .images {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
    gap: 12px;
  }
  .image {
    min-width: 0;
    padding: 0;
    border: none;
    background: none;
    text-align: left;
  }
  .pic {
    display: block;
    height: 120px;
    overflow: hidden;
    border-radius: 8px;
    border: 1px solid var(--border-strong);
    background: rgba(0, 0, 0, 0.3);
  }
  .image img {
    width: 100%;
    height: 100%;
    object-fit: contain;
  }
  img.blurred {
    filter: blur(18px);
  }
  .caption {
    display: block;
    margin-top: 4px;
    overflow: hidden;
    color: var(--muted);
    font-size: 12px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .viewer {
    position: fixed;
    inset: 0 0 var(--player-height, 0px);
    z-index: 50;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 12px;
    padding: 20px;
    background: rgba(10, 14, 22, 0.94);
  }
  .viewer img {
    min-height: 0;
    max-width: 100%;
    flex: 0 1 auto;
    object-fit: contain;
  }
  .bar {
    flex: none;
    display: flex;
    align-items: center;
    gap: 14px;
  }
</style>
