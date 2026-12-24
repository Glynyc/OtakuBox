<!-- Settings: what Windows games need, and the command for what's missing. -->
<script lang="ts">
  import { onMount } from "svelte";
  import { api, errorText } from "../lib/api";
  import { ui } from "../lib/stores/ui.svelte";
  import type { DepCheck } from "../lib/types";

  let checks = $state<DepCheck[] | null>(null);

  async function check() {
    checks = null;
    try {
      checks = await api.compatStatus();
    } catch (e) {
      checks = [];
      ui.toast(errorText(e), "error");
    }
  }
  onMount(check);

  async function copy(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      ui.toast("Copied. Paste it into a terminal.");
    } catch {
      ui.toast("Couldn't copy it.", "error");
    }
  }

  function visit(url: string) {
    api.openLink(url).catch((e) => ui.toast(errorText(e), "error"));
  }
</script>

<p class="hint">Windows games run through Proton (umu-launcher) or Wine. OtakuBox doesn't install either for you.</p>
{#if !checks}
  <p class="hint">Checking…</p>
{:else}
  <ul data-testid="compat">
    {#each checks as c (c.id)}
      <li>
        <span class={["mark", { ok: c.ok }]}>{c.ok ? "✓" : "✗"}</span>
        <div>
          <strong>{c.name}</strong>
          <div class="hint">{c.detail}</div>
          {#if c.fix}
            <pre>{c.fix}</pre>
            <button class="btn small" onclick={() => copy(c.fix!)}>Copy command</button>
            {#if c.link}<button class="btn small" onclick={() => visit(c.link!)}>Open releases page</button>{/if}
          {/if}
        </div>
      </li>
    {/each}
  </ul>
  <button class="btn small" onclick={check}>Check again</button>
{/if}

<style>
  ul {
    margin: 14px 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    gap: 12px;
    margin-bottom: 12px;
  }
  li > div {
    min-width: 0;
  }
  p {
    margin: 0;
  }
  strong {
    color: var(--text-strong);
    font-weight: 600;
  }
  .mark {
    color: #ffb4b4;
  }
  .mark.ok {
    color: #7ddc9a;
  }
  pre {
    margin: 8px 0;
    padding: 8px 10px;
    border-radius: 8px;
    border: 1px solid var(--border);
    background: rgba(10, 14, 22, 0.35);
    white-space: pre-wrap;
    word-break: break-word;
    user-select: text;
  }
</style>
