<script lang="ts">
  import { onMount } from "svelte";
  import { api, errorText } from "../lib/api";
  import { fetchTime } from "../lib/format";
  import { fetcher } from "../lib/stores/fetch.svelte";
  import { library } from "../lib/stores/library.svelte";
  import { settings } from "../lib/stores/settings.svelte";
  import { ui } from "../lib/stores/ui.svelte";
  import type { AppInfo, TitleLanguage } from "../lib/types";

  import CompatStatus from "./CompatStatus.svelte";
  import ConfirmButton from "./ConfirmButton.svelte";
  import DlsiteAccount from "./DlsiteAccount.svelte";
  import ExportImport from "./ExportImport.svelte";
  import LibraryFolders from "./LibraryFolders.svelte";

  let info = $state<AppInfo | null>(null);

  onMount(async () => {
    try {
      info = await api.appInfo();
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  });

  const LANGUAGES: { value: TitleLanguage; label: string; hint: string }[] = [
    { value: "en", label: "English", hint: "Japanese when DLsite has no English" },
    { value: "ja", label: "Japanese", hint: "The original text" },
  ];
</script>

<div class="page">
  <h1>Settings</h1>

  <section class="card">
    <h2>Library folders</h2>
    <LibraryFolders />
  </section>

  <section class="card">
    <h2>Metadata</h2>
    <fieldset>
      <legend>Show titles, circles, tags and descriptions in</legend>
      {#each LANGUAGES as lang (lang.value)}
        <label class="check">
          <input
            type="radio"
            name="title-language"
            value={lang.value}
            checked={settings.titleLanguage === lang.value}
            onchange={() => settings.setTitleLanguage(lang.value)}
          />
          {lang.label}
          <span class="hint">{lang.hint}</span>
        </label>
      {/each}
    </fieldset>
    <div class="refresh">
      <ConfirmButton
        label="Refresh whole library"
        question={`Ask DLsite about all ${library.total} works again? That takes ${fetchTime(library.total)}.`}
        disabled={fetcher.status.running || library.total === 0}
        onconfirm={() => fetcher.refreshLibrary()}
      />
      <p class="hint">
        Details and covers are kept on this computer and never fetched again by themselves. Unchanged covers are skipped.
      </p>
    </div>
  </section>

  <section class="card">
    <h2>DLsite account</h2>
    <DlsiteAccount />
  </section>

  <section class="card">
    <h2>Export and import</h2>
    <ExportImport />
  </section>

  <section class="card">
    <h2>Wine / Proton</h2>
    <CompatStatus />
  </section>

  <section class="card">
    <h2>Privacy</h2>
    <label class="check">
      <input
        type="checkbox"
        checked={settings.blurAdultCovers}
        onchange={(e) => settings.setBlurAdultCovers(e.currentTarget.checked)}
      />
      Blur covers of R-18 works
    </label>
    <p class="hint">
      For screenshots and screen sharing. A work's popup has a Show image button for its own cover.
    </p>
    <label class="check">
      <input
        type="checkbox"
        checked={settings.hideMediaInfo}
        onchange={(e) => settings.setHideMediaInfo(e.currentTarget.checked)}
        data-testid="hide-media-info"
      />
      Hide title and cover in the media widget
    </label>
    <p class="hint">
      KDE's media widget and lock screen then only show "OtakuBox" while you listen. The media keys work either way.
    </p>
  </section>

  <section class="card">
    <h2>About</h2>
    <p class="unofficial">OtakuBox is unofficial. It is not affiliated with, endorsed by or connected to DLsite.</p>
    <p class="hint">
      OtakuBox never downloads works: you download them from DLsite yourself. It only reads your library folders;
      the one thing it can change there is a game file's execute permission, after you confirm it. Games themselves may
      write their saves in their folder.
    </p>
    <dl>
      <dt>Version</dt>
      <dd>{info ? `${info.version}${info.devBuild ? " (development build)" : ""}` : "…"}</dd>
      <dt>Data folder</dt>
      <dd class="mono">{info?.dataDir ?? "…"}</dd>
      <dt>License</dt>
      <dd>GPL-3.0-or-later</dd>
    </dl>
  </section>
</div>

<style>
  .page {
    max-width: 860px;
    margin: 0 auto;
    padding: 28px 28px 60px;
  }
  h1 {
    margin: 0 0 20px;
    color: var(--text-strong);
    font-size: 26px;
  }
  .card {
    margin-bottom: 18px;
    padding: 20px 22px;
    border-radius: var(--radius-lg);
    border: 1px solid var(--border);
    background: var(--surface);
  }
  .card h2 {
    margin: 0 0 12px;
    color: var(--text-strong);
    font-size: 16px;
  }
  fieldset {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin: 0;
    padding: 0;
    border: none;
  }
  legend {
    margin-bottom: 10px;
    padding: 0;
    color: var(--muted);
    font-size: 12px;
  }
  .refresh {
    margin-top: 18px;
    padding-top: 16px;
    border-top: 1px solid var(--border);
  }
  .check {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }
  .check input {
    accent-color: var(--accent);
  }
  p.hint {
    margin: 8px 0 0;
  }
  .unofficial {
    margin: 0;
    color: var(--text-strong);
    font-weight: 600;
  }
  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 8px 20px;
    margin: 16px 0 0;
  }
  dt {
    color: var(--muted);
  }
  dd {
    margin: 0;
    word-break: break-all;
  }
</style>
