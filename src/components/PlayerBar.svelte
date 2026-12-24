<!--
  What's playing, at the bottom of the window. The backend plays, so this can come and go. It
  stays usable below an open popup.
-->
<script lang="ts">
  import { slide } from "svelte/transition";
  import { clock } from "../lib/format";
  import { noticeText, SLEEP_MINUTES, speedBlocked, SPEEDS } from "../lib/listen";
  import { player } from "../lib/stores/player.svelte";
  import Cover from "./Cover.svelte";
  import Icon from "./Icon.svelte";
  import { library } from "../lib/stores/library.svelte";

  const now = $derived(player.now);
  const blurAs = $derived(library.works.find((w) => w.id === now?.workId)?.ageRating ?? null);
  const loops = { off: "Loop: off", all: "Loop: all tracks", one: "Loop: this track" } as const;
  const nextLoop = { off: "all", all: "one", one: "off" } as const;

  /** While dragging, the knob follows the mouse and not the sound. */
  let drag = $state<number | null>(null);
  const shown = $derived(drag ?? now?.positionMs ?? 0);
  const length = $derived(Math.max(now?.lengthMs ?? 0, now?.positionMs ?? 0));

  let menu = $state<"speed" | "sleep" | null>(null);
  let minutes = $state(20);
  let mutedFrom = $state(1);

  const slowReason = $derived(now ? speedBlocked(0.5, now.video, player.state.slowVideos) : null);
  const speedNow = $derived(slowReason ? Math.max(1, player.state.speed) : player.state.speed);
  const sleeping = $derived(!!now && (now.sleepLeftS !== null || now.sleepAtEnd));

  function mute() {
    const v = player.state.volume;
    if (v > 0) mutedFrom = v;
    player.do({ do: "volume", value: v > 0 ? 0 : mutedFrom });
  }
  function sleep(m: number | null) {
    player.do({ do: "sleepIn", minutes: m });
    menu = null;
  }
  function onpointerdown(e: PointerEvent) {
    if (menu && !(e.target as HTMLElement).closest?.("[data-player-menu]")) menu = null;
  }
  function onkeydown(e: KeyboardEvent) {
    if (menu && e.key === "Escape") {
      menu = null;
      e.preventDefault();
      e.stopImmediatePropagation(); // the popup stays open
    }
  }
</script>

<svelte:window onpointerdowncapture={onpointerdown} onkeydowncapture={onkeydown} />

{#if now}
  <div class="player" data-player-bar data-testid="player-bar" role="region" aria-label="Player">
    {#if now.error || now.notice}
      <div class={["notice", { bad: now.error }]} role="status" data-testid="player-notice" transition:slide={{ duration: 120 }}>
        {now.error ?? noticeText(now.notice!)}
      </div>
    {/if}

    <button class="what" onclick={() => player.showTracks(now.workId)} title="Show the tracks">
      <span class="cover"><Cover title={now.title} image={now.cover ? { localPath: now.cover } : null} ageRating={blurAs} /></span>
      <span class="names">
        <span class="track" data-testid="player-track">{now.track}</span>
        <span class="work">{now.title}</span>
      </span>
    </button>

    <div class="mid">
      <div class="buttons">
        <button class="icon-btn" aria-label="Previous track" onclick={() => player.do({ do: "previous" })}><Icon name="previous" /></button>
        <button class="icon-btn" aria-label="Back 10 seconds" title="Back 10 seconds" onclick={() => player.do({ do: "skip", ms: -10_000 })}><Icon name="back10" /></button>
        <button class="play" aria-label={now.playing ? "Pause" : "Play"} onclick={() => player.do({ do: "toggle" })} data-testid="player-toggle">
          <Icon name={now.playing ? "pause" : "play"} size={18} />
        </button>
        <button class="icon-btn flip" aria-label="Forward 10 seconds" title="Forward 10 seconds" onclick={() => player.do({ do: "skip", ms: 10_000 })}><Icon name="back10" /></button>
        <button class="icon-btn" aria-label="Next track" disabled={now.index + 1 >= now.count && player.state.loop !== "all"} onclick={() => player.do({ do: "next" })}><Icon name="next" /></button>
      </div>
      <div class="seek">
        <span class="time">{clock(shown / 1000)}</span>
        <input
          type="range"
          aria-label="Position"
          min="0"
          max={Math.max(length, 1)}
          step="1000"
          value={shown}
          oninput={(e) => (drag = Number(e.currentTarget.value))}
          onchange={(e) => {
            player.do({ do: "seek", ms: Number(e.currentTarget.value) });
            drag = null;
          }}
          data-testid="player-seek"
        />
        <span class="time" title={now.lengthExact ? undefined : "An estimate: this file doesn't say how long it is. Playing goes on to its real end."}>
          {now.lengthMs ? `${now.lengthExact ? "" : "~"}${clock(length / 1000)}` : "–:––"}
        </span>
      </div>
    </div>

    <div class="right">
      <button class={["icon-btn", "wide", { on: player.state.loop !== "off" }]} title={loops[player.state.loop]} aria-label={loops[player.state.loop]} onclick={() => player.do({ do: "loop", mode: nextLoop[player.state.loop] })} data-testid="player-loop">
        <Icon name="repeat" />{#if player.state.loop === "one"}<small>1</small>{/if}
      </button>
      <button class={["icon-btn", "wide", { on: speedNow !== 1 }]} data-player-menu aria-label="Speed" title="Speed" aria-expanded={menu === "speed"} onclick={() => (menu = menu === "speed" ? null : "speed")} data-testid="player-speed">
        {speedNow}×
      </button>
      <button class={["icon-btn", "wide", { on: sleeping }]} data-player-menu aria-label="Sleep timer" title="Sleep timer" aria-expanded={menu === "sleep"} onclick={() => (menu = menu === "sleep" ? null : "sleep")} data-testid="player-sleep">
        <Icon name="moon" size={16} />
        {#if now.sleepLeftS !== null}<small>{clock(now.sleepLeftS)}</small>{:else if now.sleepAtEnd}<small>End</small>{/if}
      </button>
      <button class="icon-btn" aria-label={player.state.volume > 0 ? "Mute" : "Unmute"} onclick={mute}><Icon name={player.state.volume > 0 ? "volume" : "muted"} /></button>
      <input class="volume" type="range" aria-label="Volume" min="0" max="1" step="0.02" value={player.state.volume} oninput={(e) => player.do({ do: "volume", value: Number(e.currentTarget.value) })} data-testid="player-volume" />
      <button class="icon-btn" aria-label="Close the player" title="Close the player. Your position is kept." onclick={() => player.do({ do: "close" })} data-testid="player-close"><Icon name="close" size={16} /></button>
    </div>

    {#if menu === "speed"}
      <div class="menu" data-player-menu data-testid="speed-menu">
        {#each SPEEDS as s (s)}
          <button class={{ on: s === speedNow }} disabled={!!speedBlocked(s, now.video, player.state.slowVideos)} onclick={() => { player.do({ do: "speed", value: s }); menu = null; }}>{s}×</button>
        {/each}
        {#if slowReason}<p data-testid="slow-reason">{slowReason}</p>{/if}
      </div>
    {:else if menu === "sleep"}
      <div class="menu" data-player-menu data-testid="sleep-menu">
        {#each SLEEP_MINUTES as m (m)}<button onclick={() => sleep(m)}>{m} minutes</button>{/each}
        <form onsubmit={(e) => { e.preventDefault(); if (minutes >= 1) sleep(Math.round(minutes)); }}>
          <input class="input" type="number" min="1" max="1440" aria-label="Minutes" bind:value={minutes} /> min
          <button class="btn small">Set</button>
        </form>
        <button class={{ on: now.sleepAtEnd }} onclick={() => { player.do({ do: "sleepAtEnd" }); menu = null; }}>End of this track</button>
        {#if sleeping}<button onclick={() => sleep(null)}>Turn off</button>{/if}
        <p>The sound fades out first. The timer only counts while playing.</p>
      </div>
    {/if}
  </div>
{/if}

<style>
  .player {
    position: fixed;
    inset: auto 0 0;
    z-index: 110;
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(280px, 1.3fr) minmax(0, 1fr);
    align-items: center;
    gap: 20px;
    height: var(--player-height, 84px);
    padding: 0 18px;
    border-top: 1px solid var(--border-strong);
    background: var(--bg-deep);
  }
  .notice {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 100%;
    padding: 9px 18px;
    border-top: 1px solid var(--border-strong);
    background: #3b4a66;
    color: var(--text-strong);
    text-align: center;
  }
  .notice.bad {
    background: #6e3a3a;
  }
  .what {
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
    padding: 0;
    border: none;
    background: none;
    text-align: left;
  }
  .cover {
    position: relative;
    flex: none;
    width: 72px;
    height: 54px;
    overflow: hidden;
    border-radius: 6px;
  }
  .names {
    min-width: 0;
  }
  .track,
  .work {
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .track {
    color: var(--text-strong);
    font-weight: 600;
  }
  .what:hover .track {
    text-decoration: underline;
  }
  .work {
    margin-top: 3px;
    color: var(--muted);
    font-size: 12.5px;
  }
  .buttons {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
  }
  .icon-btn:disabled {
    opacity: 0.35;
    cursor: default;
  }
  .flip {
    transform: scaleX(-1);
  }
  .play {
    display: grid;
    place-items: center;
    width: 38px;
    height: 38px;
    border: none;
    border-radius: 50%;
    background: var(--accent);
    color: var(--text-strong);
  }
  .play:hover {
    filter: brightness(1.12);
  }
  .seek {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-top: 2px;
  }
  input[type="range"] {
    flex: 1;
    min-width: 0;
    height: 16px;
    margin: 0;
    accent-color: var(--accent-strong);
  }
  .time {
    flex: none;
    min-width: 44px;
    color: var(--muted);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }
  .time:first-child {
    text-align: right;
  }
  .right {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 2px;
  }
  .wide {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 4px;
    width: auto;
    min-width: 34px;
    padding: 0 7px;
    font-variant-numeric: tabular-nums;
  }
  .on {
    color: var(--accent-strong);
  }
  small {
    font-size: 11px;
  }
  .right .volume {
    flex: 0 1 90px;
  }
  .menu {
    position: absolute;
    right: 18px;
    bottom: calc(100% + 8px);
    z-index: 1;
    display: flex;
    flex-direction: column;
    width: 210px;
    padding: 6px;
    border-radius: 10px;
    border: 1px solid var(--border-strong);
    background: var(--surface);
    box-shadow: 0 12px 40px rgba(0, 0, 0, 0.5);
  }
  .menu > button {
    padding: 7px 10px;
    border: none;
    border-radius: 6px;
    background: none;
    text-align: left;
  }
  .menu > button:hover:not(:disabled) {
    background: rgba(255, 255, 255, 0.08);
  }
  .menu > button:disabled {
    opacity: 0.4;
    cursor: default;
  }
  .menu > button.on {
    color: var(--accent-strong);
  }
  .menu form {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 4px 10px;
  }
  .menu form input {
    flex: 1;
    width: 60px;
    min-height: 28px;
    padding: 3px 8px;
  }
  .menu p {
    margin: 6px 10px 4px;
    color: var(--muted);
    font-size: 12px;
    line-height: 1.45;
  }
</style>
