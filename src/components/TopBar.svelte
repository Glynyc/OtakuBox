<script lang="ts">
  import logo from "../assets/logo.svg";
  import { ui } from "../lib/stores/ui.svelte";
  import FetchStatus from "./FetchStatus.svelte";
  import Icon from "./Icon.svelte";
</script>

<header class="topbar">
  <div class="brand">
    <img src={logo} alt="" width="30" height="30" />
    <span class="wordmark">OtakuBox</span>
  </div>

  <nav>
    <button class={["tab", { active: ui.page === "library" }]} onclick={() => (ui.page = "library")}>Library</button>
    <button class={["tab", { active: ui.page === "stats" }]} onclick={() => (ui.page = "stats")} data-testid="tab-stats">Stats</button>
    <button class={["tab", { active: ui.page === "add" }]} onclick={() => (ui.page = "add")} data-testid="tab-add">Add works</button>
  </nav>

  <div class="actions">
    <FetchStatus />
    <button
      class={["icon-btn", { on: ui.page === "settings" }]}
      title="Settings"
      aria-label="Settings"
      aria-pressed={ui.page === "settings"}
      onclick={() => (ui.page = ui.page === "settings" ? "library" : "settings")}
    >
      <Icon name="settings" />
    </button>
  </div>
</header>

<style>
  .topbar {
    display: flex;
    align-items: center;
    gap: 32px;
    height: 60px;
    padding: 0 28px;
    background: var(--bg-deep);
    border-bottom: 1px solid var(--border);
    flex-shrink: 0;
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .wordmark {
    font-size: 19px;
    font-weight: 700;
    letter-spacing: 0.04em;
    color: var(--text-strong);
  }
  nav {
    display: flex;
    gap: 20px;
    height: 100%;
  }
  .tab {
    height: 100%;
    padding: 0 6px;
    background: none;
    border: none;
    border-bottom: 2px solid transparent;
    color: var(--muted);
    font-weight: 600;
    letter-spacing: 0.02em;
  }
  .tab.active {
    color: var(--text-strong);
    border-bottom-color: var(--accent-strong);
  }
  .actions {
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
  }
  .icon-btn.on {
    color: var(--text-strong);
    background: rgba(255, 255, 255, 0.08);
  }
</style>
