<!-- How one install is started: runner, Proton version, arguments, locale. -->
<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { api, errorText } from "../lib/api";
  import { ui } from "../lib/stores/ui.svelte";
  import type { GameInfo, LaunchSettings, ProtonOption, Runner } from "../lib/types";

  let { info, onsaved }: { info: GameInfo; onsaved: () => void } = $props();

  const NAMES: Record<Runner, string> = { native: "Native", umu: "Proton (umu)", wine: "Wine", custom: "Custom command" };

  const saved = (): LaunchSettings => ({
    runner: info.chosenRunner,
    args: info.args,
    customCommand: info.customCommand,
    proton: info.proton,
    japaneseLocale: info.japaneseLocale,
  });
  let form = $state<LaunchSettings>(untrack(saved));
  let protons = $state<ProtonOption[]>([]);

  const windows = $derived(info.target?.windows ?? info.defaultRunner !== "native");
  // Only what can run this kind of file.
  const runners = $derived<Runner[]>(windows ? ["umu", "wine", "custom"] : ["native", "custom"]);
  const runner = $derived(form.runner && runners.includes(form.runner) ? form.runner : info.defaultRunner);
  const changed = $derived(JSON.stringify(form) !== JSON.stringify(saved()));
  const otherPrefix = $derived(info.prefixBy && (runner === "umu" || runner === "wine") && runner !== info.prefixBy);

  onMount(async () => {
    try {
      protons = await api.listProtons();
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  });

  async function save() {
    try {
      await api.saveLaunchSettings(info.installId, $state.snapshot(form));
      onsaved();
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  }
</script>

<div class="settings" data-testid="launch-settings">
  <label>
    <span>Run with</span>
    <select class="input"
      value={form.runner && runners.includes(form.runner) ? form.runner : ""}
      onchange={(e) => (form.runner = (e.currentTarget.value || null) as Runner | null)}
    >
      <option value="">Default ({NAMES[info.defaultRunner]})</option>
      {#each runners as r (r)}<option value={r}>{NAMES[r]}</option>{/each}
    </select>
  </label>
  {#if otherPrefix}
    <p class="hint warn">
      This work's prefix was set up by {info.prefixBy === "umu" ? "Proton" : "Wine"}. Switching can upset the game, and saves
      may not carry over.
    </p>
  {/if}

  {#if runner === "umu"}
    <label>
      <span>Proton version</span>
      <select class="input" value={form.proton ?? ""} onchange={(e) => (form.proton = e.currentTarget.value || null)}>
        <option value="">Default (latest GE-Proton)</option>
        {#each protons as p (p.value)}<option value={p.value}>{p.label}</option>{/each}
      </select>
    </label>
  {/if}

  {#if runner === "custom"}
    <label>
      <span>Command</span>
      <input class="input mono" type="text" bind:value={form.customCommand} placeholder={"gamemoderun umu-run {file}"} spellcheck="false" />
    </label>
    <p class="hint">
      <code>{"{file}"}</code> is the launch file, <code>{"{folder}"}</code> the work's folder and <code>{"{prefix}"}</code> its Wine
      prefix. It isn't run by a shell.
    </p>
  {:else}
    <label>
      <span>Arguments</span>
      <input class="input mono" type="text" bind:value={form.args} placeholder="none" spellcheck="false" />
    </label>
  {/if}

  <label class="check">
    <input
      type="checkbox"
      checked={form.japaneseLocale ?? windows}
      onchange={(e) => (form.japaneseLocale = e.currentTarget.checked === windows ? null : e.currentTarget.checked)}
    />
    Japanese locale
  </label>

  {#if changed}
    <div class="row">
      <button class="btn small primary" onclick={save}>Save</button>
      <button class="btn small" onclick={() => (form = saved())}>Undo</button>
      <span class="hint">Not saved yet</span>
    </div>
  {/if}
</div>

<style>
  .settings {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin-top: 10px;
  }
  label:not(.check) {
    display: grid;
    grid-template-columns: 110px minmax(0, 1fr);
    align-items: center;
    gap: 10px;
  }
  label > span {
    color: var(--muted);
    font-size: 12.5px;
  }
  select,
  input[type="text"] {
    width: 100%;
    min-width: 0;
  }
  .check {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }
  .check input {
    accent-color: var(--accent);
  }
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  p {
    margin: 0;
  }
  .warn {
    color: #ffd9a0;
  }
</style>
