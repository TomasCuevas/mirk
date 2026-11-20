<script lang="ts">
  import type { Locale, Translate } from "../lib/i18n";
  import { settingsSectionTitle } from "../lib/screens";
  import { updateAction, updateLine, type UpdateState } from "../lib/update";

  let {
    locale,
    t,
    onLocale,
    onBack,
    version = null,
    update,
    onCheck,
    onInstall,
  }: {
    locale: Locale;
    t: Translate;
    onLocale: (locale: Locale) => void;
    /** Returns to the Ajustes index (R43/S2), through the same hash navigation as everything else. */
    onBack: () => void;
    /**
     * The version this build is running, for the Versión row.
     *
     * The interface has no version of its own to read: `scripts/version-sync.sh` keeps
     * `crates/mirk-desktop/tauri.conf.json` as the one source and copies it to `package.json` and
     * `Cargo.toml`, and nothing in `web/` is built with it. The shell owns that fact, so it hands it in
     * — and the row is drawn only once it does, because a row labelled "Versión" with an empty right
     * side states nothing at all.
     */
    version?: string | null;
    /**
     * S7 of `odd/tasks/ci-and-release.md`: the update check's state.
     *
     * It is a PROP and not this screen's own state because the shell owns the check: it runs when the
     * window opens, before any screen exists, and the mark on the Ajustes index reads the same value.
     * A screen that checked on its own would either check a second time on every visit or know nothing
     * until the reader walked in.
     */
    update: UpdateState;
    onCheck: () => void;
    onInstall: () => void;
  } = $props();

  // What the one control does depends on what the check said, so the label is derived from the state
  // rather than from a second flag this screen would have to keep in step. `null` means a check or an
  // install is already running.
  const action = $derived(updateAction(update, t));

  // The action already under way keeps its place and its words, so the row still says both what is
  // happening and what is being done about it, and it is `disabled`: a second press would ask GitHub
  // twice, or download a version that is already downloading.
  const runningLabel = $derived(
    update.kind === "installing" ? t("settings.update.install") : t("settings.update.check"),
  );

  // R15: two options are not a dropdown. A select hides one of them behind a click and draws the
  // engine's own chrome; a segmented control shows both and states the current one by position.
  const languages = [
    { code: "en", key: "language.en" },
    { code: "es", key: "language.es" },
  ] as const;
</script>

<!--
  S6 of `odd/tasks/ui-0.3.0.md`. One card, three rows: the setting on the left, what it is worth on the
  right, in the order a reader reads them. Idioma is a segmented control because it is a choice between
  two things; Versión is a value; Actualizaciones is a state AND the one action that matches it.

  Nothing else is on the card — no heading per row, no second panel, no paragraph. The old screen said
  what each block was and what the language choice reached; the board keeps not one of those sentences,
  because the three labels already name the three subjects.
-->
<section class="screen">
  <!-- R43/S2: a way back, named after the screen it returns to. -->
  <!-- R15: the arrow is the affordance; the label names where it goes. -->
  <button type="button" class="back" aria-label={t("settings.backLabel")} onclick={onBack}>
    <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor"
        stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <path d="M12.5 8h-9" />
        <path d="M7.5 4 3.5 8l4 4" />
      </svg>
    {t("settings.back")}
  </button>

  <h1>{settingsSectionTitle("app", t)}</h1>

  <ul class="rows">
    <li class="row">
      <span class="what" id="settings-app-language">{t("settings.language.heading")}</span>
      <span class="seg" role="group" aria-labelledby="settings-app-language">
        {#each languages as language (language.code)}
          <button
            type="button"
            aria-pressed={locale === language.code}
            onclick={() => onLocale(language.code as Locale)}
          >{t(language.key)}</button>
        {/each}
      </span>
    </li>

    {#if version}
      <li class="row">
        <span class="what">{t("settings.app.versionLabel")}</span>
        <!-- A version is a number to compare, so it is set in tabular figures. -->
        <span class="now">{version}</span>
      </li>
    {/if}

    <!--
      S7. The update check, in the row that names it: the shell asks GitHub when the window opens and
      this row is the only place that says what came back. Nothing is downloaded until the action is
      pressed — an update channel that installs on its own turns a background request into a change of
      the program a reader is using.
    -->
    <li class="row">
      <span class="what">{t("settings.update.heading")}</span>
      <span class="update">
        <span class="now" class:ok={update.kind === "current"}>{updateLine(update, t)}</span>
        {#if action !== null}
          <button
            type="button"
            class="btn"
            onclick={action.kind === "install" ? onInstall : onCheck}
          >{action.label}</button>
        {:else}
          <button type="button" class="btn" disabled>{runningLabel}</button>
        {/if}
      </span>
    </li>
  </ul>
</section>

<style>
  .screen {
    display: flex;
    flex-direction: column;
  }

  h1 {
    margin: 0 0 0.875rem;
  }

  .back {
    display: inline-flex;
    align-items: center;
    gap: 0.3125rem;
    align-self: flex-start;
    min-height: 1.75rem;
    margin: 0 0 0.5rem;
    padding: 0 0.6875rem 0 0.5rem;
    border: 1px solid var(--line);
    border-radius: var(--r-full);
    background: var(--surface-1);
    color: var(--fg);
    font: inherit;
    font-size: var(--text-xs);
    font-weight: var(--weight-medium);
    cursor: pointer;
    transition:
      background var(--fast) var(--ease),
      border-color var(--fast) var(--ease);
  }

  .back svg {
    color: var(--brand);
    transition: transform var(--fast) var(--ease);
  }

  .back:hover {
    background: var(--surface-2);
    border-color: var(--line-strong);
  }

  .back:hover svg {
    transform: translateX(-2px);
  }

  /* Three settings, three rows, ONE card. The measure is capped at 46rem even on a window a thousand
     pixels wide: three short rows stretched across it stop reading as a card and start reading as a
     table nobody asked for. */
  .rows {
    list-style: none;
    margin: 0;
    padding: 0;
    width: 100%;
    max-width: 46rem;
    overflow: hidden;
    border: 1px solid var(--line);
    border-radius: var(--r-lg);
    background: var(--surface);
  }

  /* The setting on the left, what it is worth on the right. The divider is between rows and never
     above the first one, so the card has one edge and not a border inside a border. */
  .row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: 0.625rem;
    padding: 0.6875rem 0.8125rem;
    border-top: 1px solid var(--line);
  }

  .row:first-child {
    border-top: 0;
  }

  .what {
    font-size: var(--text-sm);
  }

  /* A value is read, not chosen, so it is the muted voice of the pair; the version is a number to
     compare, hence the tabular figures. */
  .now {
    font-size: var(--text-xs);
    color: var(--fg-muted);
    font-variant-numeric: tabular-nums;
  }

  /* "Mirk está al día" is the one state that is a good answer, and the board says so in green. */
  .now.ok {
    color: var(--success);
  }

  /* The language is a choice between exactly two things, so both are on screen: the current one is the
     filled half of the pill, and choosing the other is one click rather than two. */
  .seg {
    display: inline-flex;
    gap: 0.125rem;
    padding: 0.125rem;
    border: 1px solid var(--line);
    border-radius: var(--r-full);
    background: var(--surface-1);
  }

  .seg button {
    min-height: 1.625rem;
    padding: 0 0.6875rem;
    border: 0;
    border-radius: var(--r-full);
    background: none;
    color: var(--fg-muted);
    font: inherit;
    font-size: var(--text-xs);
    cursor: pointer;
    transition:
      background var(--fast) var(--ease),
      color var(--fast) var(--ease);
  }

  .seg button:hover {
    color: var(--fg);
  }

  /* The pressed half is the one the reader chose, so it carries the fill rather than a second label. */
  .seg button[aria-pressed="true"] {
    background: var(--fg);
    color: var(--fg-on-loud);
    font-weight: var(--weight-semibold);
  }

  /* The state and the action sit on one line: what happened, then what may be done about it. */
  .update {
    display: flex;
    align-items: center;
    gap: 0.625rem;
  }

  .btn {
    min-height: 1.75rem;
    padding: 0 0.6875rem;
    border: 1px solid var(--line);
    border-radius: var(--r-sm);
    background: var(--surface-1);
    color: var(--fg);
    font: inherit;
    font-size: var(--text-xs);
    cursor: pointer;
    transition:
      background var(--fast) var(--ease),
      border-color var(--fast) var(--ease);
  }

  .btn:hover:not(:disabled) {
    background: var(--surface-2);
    border-color: var(--line-strong);
  }

  /* An action already running stays where it was and keeps naming what it started; it stops looking
     pressable, because pressing it again is not a thing that can happen. */
  .btn:disabled {
    color: var(--fg-subtle);
    cursor: default;
  }
</style>
