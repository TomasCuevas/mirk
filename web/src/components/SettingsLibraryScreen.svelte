<script lang="ts">
  import type { Translate } from "../lib/i18n";
  import {
    describeScanSummary,
    scanErrorLine,
    scanFailureLine,
    type FailureReason,
    type ScanReport,
  } from "../lib/library";
  import {
    describeCoveredFolder,
    describeRemoval,
    describeWatchedFolders,
    settingsSectionTitle,
    type FolderRefusal,
    type FolderRemoval,
    type WatchedFolder,
  } from "../lib/screens";
  import { invoke } from "../lib/tauri";
  import Modal from "./Modal.svelte";

  let {
    folders,
    foldersError,
    t,
    scanning,
    scanReport,
    scanError,
    onScan,
    onOpenFolder,
    removal,
    onAskRemoval,
    onConfirmRemoval,
    onCancelRemoval,
    refusal,
    onCloseRefusal,
    inTauri,
    onBack,
  }: {
    folders: WatchedFolder[] | null;
    foldersError: string | null;
    t: Translate;
    scanning: boolean;
    scanReport: ScanReport | null;
    /** The scan's own failure, with the cause the folder walk or the store produced (S2). */
    scanError: FailureReason | null;
    onScan: (folder: string) => Promise<void>;
    onOpenFolder: (path: string) => void;
    removal: FolderRemoval | null;
    onAskRemoval: (id: number) => void;
    onConfirmRemoval: () => void;
    onCancelRemoval: () => void;
    refusal: FolderRefusal | null;
    onCloseRefusal: () => void;
    inTauri: boolean;
    /** Returns to the Ajustes index (R43/S2), through the same hash navigation as everything else. */
    onBack: () => void;
  } = $props();

  const folderMessage = $derived(describeWatchedFolders(folders, t));

  let folder = $state("");

  // R11: the primary route is the system's own folder browser, so a person does not have to know where
  // a folder lives in order to nominate it. It is a command of ours rather than the dialog plugin's own
  // JavaScript API, for this project's usual reason: the screens call our thin commands and the
  // decision stays on the Rust side, where it is testable without a display.
  async function pickFolder(): Promise<void> {
    if (!inTauri) {
      return;
    }
    try {
      const picked = await invoke<string | null>("pick_folder");
      // Cancelling is a normal answer rather than a mistake: it changes nothing and says nothing.
      if (picked !== null) {
        folder = picked;
      }
    } catch (error) {
      // A dialog that cannot open at all is a real failure, and there is no screen for it here.
      console.error("the folder chooser could not be opened", error);
    }
  }

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    const path = folder.trim();
    if (path === "") {
      return;
    }
    // R22 is decided where the watched folders are held, because the refusal is a fact about the store
    // rather than about this form: the screen hands the path over and the answer comes back as a prop.
    await onScan(path);
  }
</script>

<!--
  S4 of `odd/tasks/ui-0.3.0.md`. The Biblioteca sub-screen as the approved board draws it: the way back,
  the title, a card of watched folders, a card to scan, and one line of reach. The purpose paragraph an
  earlier round added is gone — a screen that needs a sentence explaining itself has too much on it.

  These two cards belong together because they answer one question — what mirk reads — and they were two
  of the five flat blocks that made Ajustes unreadable. Nothing about them changed in the move: every
  action, its confirmation and its failure sentence came here with its tests.

  The board also draws a document count on every row and a total in the folders header. The data does not
  exist in this screen's props (`WatchedFolder` carries no count and nothing supplies one), so the counts
  are deliberately absent rather than drawn as a zero or a dash, which would be a false statement about
  the library. They are owed to a follow-up task that carries the counts through the store and the shell.

  S9 of `odd/tasks/suggestions-screen.md` took the third block away: the queue of suggestions has a screen
  of its own (`#/suggestions`), reached from Biblioteca's own access, and it is the only place the queue is
  read or decided. Two places showing the same queue are two places that drift apart, so this screen keeps
  the folders and the scan and states neither the queue nor anything about it.
-->
<section class="screen">
  <!-- R43/S2: a way back that does not depend on the bottom navigation, named after the screen it
       returns to. It calls the same navigation the navbar's Ajustes button uses, so there is one
       mechanism rather than two. -->
  <!-- R15: the arrow is the affordance; the label names where it goes. -->
  <button
    type="button"
    class="back"
    aria-label={t("settings.backLabel")}
    onclick={onBack}
  >
    <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor"
        stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <path d="M12.5 8h-9" />
        <path d="M7.5 4 3.5 8l4 4" />
      </svg>
    {t("settings.back")}
  </button>

  <h1>{settingsSectionTitle("library", t)}</h1>

  <div class="panels">
    <section class="panel" aria-labelledby="folders-title">
      <!-- R15: the card states how many folders it holds, so the screen can be read without opening
           anything. With the document counts deferred, this is the only number the card can state
           truthfully. -->
      <div class="panel-head">
        <h2 id="folders-title">{t("settings.folders.heading")}</h2>
        {#if folders !== null && folders.length > 0}
          <span class="badge">{folders.length}</span>
        {/if}
      </div>
      {#if foldersError !== null}
        <p class="state error">{t("settings.folders.error", { message: foldersError })}</p>
      {:else if folderMessage !== null}
        <p class="state">{folderMessage}</p>
      {:else}
        <ul class="folders">
          {#each folders ?? [] as watched (watched.id)}
            <li class="folder">
              <!-- R24: the path itself is the control, so clicking a folder's own address opens it in
                   the file manager — which is what a person means when they click a folder. -->
              <button
                type="button"
                class="path"
                title={t("settings.folders.open", { path: watched.path })}
                onclick={() => onOpenFolder(watched.path)}
              >{watched.path}</button>
              <!-- S4 draws the scope; the enabled/disabled state is not decoration and must not be lost:
                   a paused watch is why a folder stops bringing documents in, so it rides on the same
                   line instead of disappearing with the rest of the old row. -->
              <span class="scope">
                {watched.recursive
                  ? t("settings.folders.recursive")
                  : t("settings.folders.notRecursive")} ·
                {watched.enabled
                  ? t("settings.folders.enabled")
                  : t("settings.folders.disabled")}
              </span>
              <!-- R27: removing a watch takes the folder's documents out of the library with it, so it
                   is a destructive action and it asks first: the click opens the plan, and the modal
                   states how many documents leave before anything happens. -->
              <button
                type="button"
                class="remove"
                aria-label={t("settings.folders.removeFolder", { path: watched.path })}
                onclick={() => onAskRemoval(watched.id)}
              >{t("settings.folders.remove")}</button>
            </li>
          {/each}
        </ul>
      {/if}
    </section>

    <section class="panel" aria-labelledby="scan-title">
      <div class="panel-head">
        <h2 id="scan-title">{t("settings.folders.scanHeading")}</h2>
      </div>
      <div class="scan">
        <form onsubmit={submit}>
          <!--
            R25: the section is composed rather than stacked. The folder being acted on is the subject,
            so the status line states it beside the dot; the two things a person can DO with it sit
            together in one row; and the manual route is a quiet link, because it is another way to fill
            the same subject rather than a box of its own.
          -->
          <p class="field status" role="status">
            <span class="dot" aria-hidden="true"></span>
            {#if scanning}
              <span>{t("scan.running")}</span>
              {#if folder.trim() !== ""}
                <span class="where">{folder}</span>
              {/if}
            {:else if folder === ""}
              <span class="empty">{t("scan.noFolder")}</span>
            {:else}
              <span class="where">{folder}</span>
            {/if}
          </p>

          <div class="actions">
            {#if inTauri}
              <button type="button" class="secondary" onclick={pickFolder}>{t("scan.choose")}</button>
            {/if}
            <!-- The scan is the action this card exists for, so it is the prominent one — and it stays
                 disabled until there is a path, which is the shape of every form a person already knows. -->
            <button type="submit" disabled={scanning || folder.trim() === ""}>{t("scan.action")}</button>
          </div>

          <details class="manual">
            <summary>{t("scan.manual")}</summary>
            <input
              bind:value={folder}
              placeholder={t("scan.placeholder")}
              aria-label={t("scan.folderLabel")}
            />
          </details>
        </form>

        {#if scanError !== null}
          <p class="state error">{scanErrorLine(scanError, t)}</p>
        {/if}

        {#if scanReport !== null}
          <p class="last">{describeScanSummary(scanReport, t)}</p>
          {#if scanReport.failures.length > 0}
            <ul class="failures">
              {#each scanReport.failures as failure}
                <li>{scanFailureLine(failure, t)}</li>
              {/each}
            </ul>
          {/if}
        {/if}
      </div>
    </section>
  </div>

  <!-- S4: ONE line of reach at the bottom, because the three facts it states are one fact: what Mirk
       does with a folder and what it does not. -->
  <p class="reach">{t("settings.library.reach")}</p>
</section>

<!--
  R26: what used to be a line under the form is a modal now, and the same modal serves both things that
  need one. Only one can be open at a time, and the removal wins the tie: it is the one that was asked
  for by a click and the one that is waiting on an answer.
-->
{#if removal !== null}
  <Modal title={t("settings.folders.removalTitle")} onClose={onCancelRemoval}>
    <!-- The modal names its own subject: with two folders watched, "this folder" without a path would
         leave the reader to remember which button they pressed. -->
    <p class="detail path">{removal.folder.path}</p>
    <p>{describeRemoval(removal, t)}</p>
    <!-- Only when the removal is partial: with nothing leaving, the sentence above has already said
         that the documents are covered by another watch, and following it with "documents another
         watched folder covers stay" would repeat it. -->
    {#if removal.kept.length > 0 && removal.documents.length > 0}
      <p class="detail">{t("settings.folders.removalKept")}</p>
    {/if}
    {#if removal.documents.length > 0}
      <p class="detail">{t("settings.folders.removalRecover")}</p>
    {/if}
    <div class="actions">
      <button type="button" class="secondary" onclick={onCancelRemoval}>
        {t("settings.folders.removalCancel")}
      </button>
      <button type="button" class="danger" onclick={onConfirmRemoval}>
        {t("settings.folders.removalConfirm")}
      </button>
    </div>
  </Modal>
{:else if refusal !== null}
  <Modal title={t("scan.refusedTitle")} onClose={onCloseRefusal}>
    <p>{describeCoveredFolder(refusal.covered, refusal.candidate, t)}</p>
    <div class="actions">
      <button type="button" onclick={onCloseRefusal}>{t("scan.refusedClose")}</button>
    </div>
  </Modal>
{/if}

<style>
  .screen {
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
  }

  h1 {
    margin: 0;
  }

  /* The way back is a control, not a caption: 28 px of height, its own border and fill, and a chevron
     in the mark's colour so the direction reads before the word does. */
  .back {
    display: inline-flex;
    align-items: center;
    align-self: flex-start;
    gap: 0.3rem;
    min-height: 1.75rem;
    padding: 0 0.7rem 0 0.5rem;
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

  /* S4: one column below 52 rem, two above it. The measure is capped at both sizes, so a row of text
     never stretches to the width of a very wide window. */
  .panels {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 0.625rem;
    max-width: 34rem;
  }

  .reach {
    margin: 0.125rem 0 0;
    max-width: 34rem;
    font-size: var(--text-xs);
    line-height: 1.5;
    color: var(--fg-subtle);
  }

  @media (min-width: 52rem) {
    .panels {
      grid-template-columns: 1.15fr 1fr;
      gap: 0.875rem;
      align-items: start;
      max-width: 46rem;
    }

    .reach {
      max-width: 46rem;
    }
  }

  /* The block's name, as an eyebrow: small caps is what tells a reader this line names the block below
     it rather than starting a paragraph. */
  h2 {
    margin: 0;
    font-size: var(--text-xs);
    font-weight: var(--weight-semibold);
    text-transform: uppercase;
    letter-spacing: var(--tracking-wide);
    color: var(--fg-muted);
  }

  .panel {
    border: 1px solid var(--line);
    border-radius: var(--r-lg);
    background: var(--surface);
    overflow: hidden;
  }

  /* The name and the count on the other side of the same line: the two cards share a header shape
     instead of two headings floating at two distances. */
  .panel-head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--space-2);
    padding: 0.6875rem 0.8125rem 0.5625rem;
  }

  .badge {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 1.1rem;
    height: 1.1rem;
    padding: 0 0.35rem;
    border-radius: var(--r-full);
    background: var(--surface-2);
    color: var(--fg-subtle);
    font-size: var(--text-xs);
    font-variant-numeric: tabular-nums;
  }

  .state {
    margin: 0;
    color: var(--fg-muted);
  }

  .panel > .state {
    padding: 0 0.8125rem 0.8125rem;
  }

  .state.error {
    color: var(--danger);
  }

  /* The scan's own failures and last-scan line follow the form, so they need the same breathing
     room the form's own gaps give its rows. */
  .scan .state {
    margin: 0.5rem 0 0;
  }

  /* Una carpeta, una fila: la ruta se toca para abrirla, y abajo lo que vale y el quitar. */
  .folders {
    list-style: none;
    margin: 0;
    padding: 0;
  }

  .folder {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    column-gap: 0.625rem;
    row-gap: 2px;
    align-items: baseline;
    padding: 0.625rem 0.8125rem;
    border-top: 1px solid var(--line);
  }

  /* R21 and R24: the watched folder's address is a control (it opens the folder) and reads at the row's
     own size; the ellipsis keeps a long absolute path from pushing the row around. */
  .folder .path {
    display: block;
    min-width: 0;
    max-width: 100%;
    padding: 0;
    border: 0;
    background: none;
    color: var(--fg);
    font: inherit;
    font-size: var(--text-sm);
    text-align: left;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    cursor: pointer;
    transition: color var(--fast) var(--ease);
  }

  .folder .path:hover {
    color: var(--brand);
  }

  .scope {
    grid-column: 1;
    font-size: var(--text-xs);
    color: var(--fg-subtle);
  }

  /* R27: the way to stop watching a folder, which takes the folder's documents with it. It is still a
     small secondary control because the confirmation, not the button, is where the consequence is
     stated — which is the point of asking. */
  .remove {
    grid-column: 2;
    grid-row: 2;
    justify-self: end;
    padding: 2px 9px;
    border: 1px solid var(--line);
    border-radius: var(--r-full);
    background: none;
    color: var(--fg-muted);
    font: inherit;
    font-size: var(--text-xs);
    line-height: 1.5;
    cursor: pointer;
    transition:
      color var(--fast) var(--ease),
      border-color var(--fast) var(--ease);
  }

  .remove:hover {
    color: var(--danger);
    border-color: rgba(229, 138, 149, 0.45);
  }

  .scan {
    padding: 2px 0.8125rem 0.8125rem;
  }

  /* R25: the folder the card acts on, as a readout. It is styled like a field because that is what it
     is — the value the actions below apply to — and it wraps anywhere, because an absolute path is long
     and pushing the layout around is worse than breaking a line. */
  .field {
    margin: 0;
    padding: 0.45rem 0.55rem;
    display: block;
    border: 1px solid var(--line);
    border-radius: var(--r-sm);
    background: var(--surface-1);
    font-size: var(--text-xs);
    color: var(--fg-muted);
    overflow-wrap: anywhere;
    box-sizing: border-box;
    width: 100%;
  }

  /* The status line: the dot states that this row is the scan's own state, and the subject sits beside
     it rather than in a sentence of its own. */
  .status {
    display: flex;
    align-items: center;
    gap: 7px;
    min-width: 0;
    font-size: var(--text-sm);
    color: var(--fg);
  }

  .dot {
    flex: none;
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--info);
    box-shadow: 0 0 0 3px rgba(169, 184, 240, 0.18);
  }

  .status .where {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--text-xs);
    color: var(--fg-muted);
  }

  .field .empty {
    color: var(--fg-subtle);
  }

  .detail {
    font-size: var(--text-xs);
    color: var(--fg-muted);
  }

  .detail.path {
    overflow-wrap: anywhere;
  }

  input {
    height: 2.5rem;
    padding: 0 0.55rem;
    border: 1px solid var(--line);
    border-radius: var(--r-sm);
    background: var(--surface-1);
    font: inherit;
    font-size: var(--text-sm);
    color: var(--fg);
    box-sizing: border-box;
    max-width: 100%;
  }

  input::placeholder {
    color: var(--fg-subtle);
  }

  form {
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 0.6rem;
  }

  /* R25: the two things a person can do here, side by side, so they read as one set of actions rather
     than as two unrelated rows of the same weight. */
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
  }

  .scan .actions button {
    flex: 1;
    min-height: 2rem;
  }

  /* The manual route: a quiet link, because it is another way to fill the subject above and not a block
     of its own. The browser's own disclosure triangle is removed rather than shown. */
  .manual summary {
    list-style: none;
    cursor: pointer;
    color: var(--fg-muted);
    font-size: var(--text-xs);
    text-decoration: underline;
    text-underline-offset: 0.15em;
    width: fit-content;
    transition: color var(--fast) var(--ease);
  }

  .manual summary:hover {
    color: var(--fg);
  }

  .manual summary::-webkit-details-marker {
    display: none;
  }

  .manual input {
    margin-top: 0.4rem;
    width: 100%;
  }

  /* The last scan says its own sentence, quietly, because it is the outcome of an earlier action and
     not the card's current state. */
  .last {
    margin: 0.5rem 0 0;
    font-size: var(--text-xs);
    color: var(--fg-subtle);
  }

  /* The one loud control in the application: a white fill with the canvas colour as its text, which is
     the reference's own primary. Everything that is not the primary is `secondary` — a raised surface
     with a hairline — so the screen has one place to look first. */
  button {
    padding: 0.45rem 0.8rem;
    border: 1px solid var(--fg);
    border-radius: var(--r-md);
    background: var(--fg);
    color: var(--fg-on-loud);
    font: inherit;
    font-size: var(--text-sm);
    cursor: pointer;
  }

  button.secondary {
    background: var(--surface-1);
    border-color: var(--line);
    color: var(--fg);
  }

  button.secondary:hover:not(:disabled) {
    background: var(--surface-2);
    border-color: var(--line-strong);
  }

  /* Destruction is its own colour, and its text is the canvas rather than white: white on this red is
     under 3:1, and a destructive control is the last place to spend contrast. */
  button.danger {
    background: var(--danger);
    border-color: var(--danger);
    color: var(--fg-on-loud);
  }

  button:disabled {
    opacity: 0.42;
    cursor: not-allowed;
  }

  .failures {
    list-style: none;
    margin: 0.5rem 0 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
    font-size: var(--text-xs);
    color: var(--danger);
  }

  .failures li {
    overflow-wrap: anywhere;
  }

  /* `styles/tokens.css` already collapses every transition for a reader who asked for less motion;
     this rule keeps the component honest on its own as well. */
  @media (prefers-reduced-motion: reduce) {
    .back,
    .back svg,
    .folder .path,
    .remove,
    .manual summary {
      transition: none;
    }
  }
</style>
