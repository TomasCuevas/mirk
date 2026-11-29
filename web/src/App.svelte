<script lang="ts">
  import { onMount } from "svelte";
  import { translate, type Locale } from "./lib/i18n";
  import {
    LIBRARY_CHANGED_EVENT,
    documentActionOutcome,
    failureReason,
    folderActionOutcome,
    startLibraryRefresh,
    type FailureReason,
    type HomeCategory,
    type LibraryEntry,
    type OpenedDocument,
    type OpenedFolder,
    type ScanReport,
  } from "./lib/library";
  import {
    coveringFolder,
    hashForScreen,
    hashForView,
    navbarScreen,
    isScreen,
    readerOrigin,
    viewFromHash,
    type FolderRefusal,
    type FolderRemoval,
    type ReaderOrigin,
    type Screen,
    type SettingsSection,
    type View,
    type WatchedFolder,
  } from "./lib/screens";
  import { OPEN_SCREEN_EVENT, invoke, listen, runningInTauri, type Unlisten } from "./lib/tauri";
  import { loadLanguage, loadWindowLayout, saveLanguage, saveWindowLayout } from "./lib/settings";
  // S7 of `odd/tasks/ci-and-release.md`. The rule lives in `update.ts` (states, words, the percentage) and
  // the plugin lives in `updater.ts`; the shell is where the two are joined, because the check belongs to
  // the application's launch and not to any screen.
  import { checked, failed, installing, isUpdateWaiting, type UpdateState } from "./lib/update";
  import { desktopUpdater, type UpdatePort } from "./lib/updater";
  // L56. The suggestion queue's pure decisions live in their own module: what the section says in
  // each of its three states, what a decision does to the list, and what to do when one fails.
  import {
    detectorAfterFailure,
    detectorBelief,
    detectorSettled,
    suggestionOutcome,
    withoutSuggestion,
    type DetectorBelief,
    type Suggestion,
  } from "./lib/suggestions";
  import {
    DEFAULT_WINDOW_LAYOUT,
    fullScreen,
    gridCardMinimum,
    gridColumns,
    interfaceFontSize,
    isWindowLayout,
    loadWindowMaximized,
    loadWindowPreset,
    navMode,
    RESTORE_WINDOW_LAYOUT,
    WINDOW_LAYOUT_CHANGED_EVENT,
    type ReaderBar,
    type WindowControl,
    type WindowLayout,
  } from "./lib/window";
  import CategoryScreen from "./components/CategoryScreen.svelte";
  import HomeScreen from "./components/HomeScreen.svelte";
  import LibraryScreen from "./components/LibraryScreen.svelte";
  import Navbar from "./components/Navbar.svelte";
  import ReaderScreen from "./components/ReaderScreen.svelte";
  import SettingsScreen from "./components/SettingsScreen.svelte";
  import SettingsAppScreen from "./components/SettingsAppScreen.svelte";
  import SettingsLibraryScreen from "./components/SettingsLibraryScreen.svelte";
  import SettingsWindowScreen from "./components/SettingsWindowScreen.svelte";
  import SuggestionsScreen from "./components/SuggestionsScreen.svelte";
  import WindowBar from "./components/WindowBar.svelte";

  const inTauri = runningInTauri();

  let locale = $state<Locale>("en");
  const t = $derived(translate(locale));

  // S2–S4 of `odd/tasks/window-layout.md`. The layout is the reader's stored choice, and the shell is
  // where it becomes the grid's column count: every screen hands its entries to the same grid, so the
  // value is published here once instead of being threaded through each screen. The desktop process
  // sizes the window from the same stored value, which is what keeps "three per row" from meaning a
  // narrow window with three squeezed cards.
  let windowLayout = $state<WindowLayout>(DEFAULT_WINDOW_LAYOUT);

  // S20 of `odd/tasks/ui-0.3.0.md`: the stored layout is what the reader ASKED for, and it is not evidence
  // of what the window is. These two are the measurements that are. The width is the shell's own — the
  // webview fills the window, so its viewport IS the window in CSS pixels — and the maximize state is the
  // desktop process's, because only it can ask the window manager. `null` means not measured / not answered
  // yet, which is a state of its own: it is what keeps the control from guessing.
  let windowWidth = $state<number | null>(measureWindowWidth());
  let windowMaximized = $state<boolean | null>(null);

  // S3 of `odd/tasks/navigation.md` and S20: the sidebar is the full screen's arrangement, so it takes the
  // two facts — the mode the reader asked for, and a window measured wide enough to hold the navigation
  // column. An `auto` store over a preset's window used to draw it anyway, which is the owner's report.
  const sidebar = $derived(navMode(windowLayout, windowWidth) === "side");
  // R7 of `odd/tasks/desktop-chrome.md`: full screen is the layout a store that has never chosen
  // opens with, so "restore" cannot fall back to the default — it returns to three per row, which
  // the user named. A reader who chose a preset still gets that preset back while the application
  // runs, because the choice is remembered below.
  let lastPreset = $state<WindowLayout>(RESTORE_WINDOW_LAYOUT);
  /**
   * Whether the window really is in the full-screen arrangement, which is what the maximize control draws
   * (S20).
   *
   * It is not `windowLayout === "auto"`: that read the store, so the button reported the reader's
   * preference rather than the window, and it showed pressed over a preset-sized viewport. `null` while the
   * process has not said what the window is — the bar draws that state neither pressed nor guessed.
   */
  const maximized = $derived(fullScreen(windowMaximized, windowWidth));

  // Navigation is a hash so a reload keeps the reader on the screen they were looking at. The
  // initial value is Inicio; `onMount` reads the real hash and a `hashchange` listener keeps
  // back/forward working. A view is either a navbar screen or one home category's own list (B2).
  let view = $state<View>({ kind: "screen", screen: "home" });

  // The one scrolling container of the shell (only the screen between the top bar and the navbar
  // scrolls). Bound so a navigation can put the reader back at the top of the screen they just chose.
  let scroller = $state<HTMLElement | null>(null);

  let entries = $state<LibraryEntry[]>([]);
  let libraryLoading = $state(true);
  /**
   * The listing's failure, with the cause the store classified (S2 of `odd/tasks/error-phrases.md`).
   *
   * It holds the two fields the desktop rejects with — the raw reason for the log and the catalogue code
   * the screens translate — instead of the whole rejection stringified: `String(error)` on a labelled
   * failure would keep neither, and the screens would have nothing to translate.
   */
  let libraryError = $state<FailureReason | null>(null);

  // `null` until the store answers, for the same reason as the providers.
  let folders = $state<WatchedFolder[] | null>(null);
  let foldersError = $state<string | null>(null);

  /**
   * S7: what the update check has to say, and nothing more until the reader asks.
   *
   * `idle` is the honest state before the launch check answers — not "up to date", which is a claim about
   * GitHub that has not been made yet.
   */
  let update = $state<UpdateState>({ kind: "idle" });
  /** The discreet mark on Ajustes: a newer version exists and nobody has claimed it. */
  const updateWaiting = $derived(isUpdateWaiting(update));
  /**
   * The plugin, built once when the shell starts, and only inside the desktop application.
   *
   * `null` outside the shell is what makes every handler below a no-op in a plain browser: there is no
   * manifest to ask and no bundle to install, and the Ajustes row stays at "not checked in this window".
   */
  let updater: UpdatePort | null = null;

  // L56. `null` until the store answers, for the same reason as the providers and the folders: "still
  // checking" and "nothing is waiting for a decision" are different facts, and the section says which.
  let suggestions = $state<Suggestion[] | null>(null);
  /**
   * The queue itself could not be read. It is its own state, and therefore its own sentence, because a read
   * that failed is not a decision that was attempted: the panel and the suggestions screen used to share one
   * sentence whose words claim a decision was not recorded, which is false about a read.
   */
  let suggestionReadError = $state<string | null>(null);
  /**
   * A decision the reader made was not recorded. Separate from the read failure above for the same reason,
   * mirrored: this one IS about a decision, and it keeps the sentence that says so.
   */
  let suggestionDecisionError = $state<string | null>(null);
  /**
   * The desktop's own history could not be read this run (S10 of `odd/tasks/suggestions-screen.md`).
   *
   * Its own state rather than a second meaning for `suggestionReadError`, because it is a fact about the
   * SOURCE and not about the queue: the queue may still hold what earlier runs found, and the screen says
   * so beside the list rather than instead of it. It is also why `NotSupported` stays distinguishable from
   * "nothing is waiting" — this stays the failure, and the detector belief stays the claim about the machine
   * (L61 of `odd/tasks/pdf-progress-tracker.md`).
   */
  let historyError = $state<string | null>(null);
  /** Four beliefs, not a flag: only "unsupported" is a permanent fact about the machine (L63). */
  let detector = $state<DetectorBelief>("unknown");
  // True while a decision is being recorded, so neither button can be pressed twice — the backend
  // refuses a second decision on the same row, and the interface must not be the one to offer it.
  let deciding = $state(false);

  // R27 (L42). What removing a watched folder would take with it, while the confirmation is open. It is
  // the store's own plan and not a guess: the count the modal states comes from the same computation the
  // removal carries out, so the two cannot disagree.
  let removal = $state<FolderRemoval | null>(null);

  // R22. A folder inside a watched one is refused before anything is scanned, and the refusal is held
  // here rather than in the screen for the same reason the card's folder status is: the screen renders,
  // and the decisions live where the data does. Both of this screen's modals read from props, which is
  // also what lets a test see them without typing into an input.
  let refusal = $state<FolderRefusal | null>(null);

  let scanning = $state(false);
  let scanReport = $state<ScanReport | null>(null);
  /**
   * The scan's own failure, with the cause the folder walk or the store produced (S2).
   *
   * `scan.error` is not a new envelope: the spec's context quotes it, and a banner left in English over a
   * translated failure list is the defect the owner reported.
   */
  let scanError = $state<FailureReason | null>(null);

  // R27. A folder removal takes that folder's documents with it, so the listing is momentarily empty
  // while the store is written. It is one of the explicit changes that is "in flight" for the screens.
  let removing = $state(false);

  // L47. True while a read the reader caused is running: the first load, a scan, or a folder removal.
  // The screens turn this into a loader through `libraryView` instead of their empty state, so an empty
  // listing never says "there is nothing" while the work is still in progress. The fifteen-second
  // re-read is deliberately NOT here: `refreshLibrary` raises no flag, so it stays silent over a listing
  // that already has content — which is why it is a separate path from the first load.
  const libraryInFlight = $derived(libraryLoading || scanning || removing);

  // R1 (L22). The language is not the interface's private state: the desktop process builds the
  // tray's words from the same stored value, so it is read when the interface starts and written
  // when the user chooses one. A read that fails leaves the default standing and is reported to the
  // console; a write that fails must never take the switch away from the user, so the screen changes
  // language either way and the failure is reported rather than discarded.
  async function loadStoredLanguage(): Promise<void> {
    try {
      const stored = await loadLanguage(invoke);
      if (stored) {
        locale = stored;
      }
    } catch (error) {
      console.error("the stored language could not be read", error);
    }
  }

  async function chooseLocale(next: Locale): Promise<void> {
    locale = next;
    if (!inTauri) {
      return;
    }
    try {
      await saveLanguage(invoke, next);
    } catch (error) {
      console.error("the language could not be stored", error);
    }
  }

  /** The shell's own width in CSS pixels, or `null` where there is no viewport to measure. */
  function measureWindowWidth(): number | null {
    return typeof window === "undefined" ? null : window.innerWidth;
  }

  // S20: the window's own state, asked for instead of inferred from the store.
  //
  // The interface cannot see the window manager, and the store only holds what the reader asked for, so
  // "is the window maximized" is a question for the process that owns the window. `null` — no answer yet, or
  // an answer this build cannot read — stays `null` rather than becoming `false`: the bar draws that as
  // neither pressed nor guessed. A failed read is reported and the shell keeps drawing the layout the store
  // gives it, the same way a failed layout read does; the next resize or layout change asks again.
  async function refreshWindowMaximized(): Promise<void> {
    try {
      windowMaximized = await loadWindowMaximized(invoke);
    } catch (error) {
      console.error("the window's maximize state could not be read", error);
    }
  }

  // S3: the stored layout is read at startup so the grid matches the window the desktop process already
  // sized. A failed read is reported and the default stands, the same way a failed language read is.
  async function loadStoredWindowLayout(): Promise<void> {
    try {
      const stored = await loadWindowLayout(invoke);
      if (stored) {
        windowLayout = stored;
        if (stored !== "auto") {
          lastPreset = stored;
        }
      }
    } catch (error) {
      console.error("the stored window layout could not be read", error);
    }
  }

  // S3: the layout says what the window is now; the preset says which rows it comes back to when it
  // leaves full screen. The process resolves its own fallback, so a non-null answer is the value its own
  // drag would use — the two halves must not answer that question differently. A failed read is reported
  // and the fallback stands, the same way a failed layout read is.
  async function loadStoredWindowPreset(): Promise<void> {
    try {
      const remembered = await loadWindowPreset(invoke);
      if (remembered) {
        lastPreset = remembered;
      }
    } catch (error) {
      console.error("the stored window preset could not be read", error);
    }
  }

  // Choosing a layout is one command: the desktop process stores it and sizes its window from it. The
  // grid changes at once, because the reader pressed a choice and must see it; a failure then re-reads
  // the store rather than leaving the grid claiming a layout the window never took.
  async function chooseWindowLayout(next: WindowLayout): Promise<void> {
    if (next !== "auto") {
      lastPreset = next;
    }
    windowLayout = next;
    if (!inTauri) {
      return;
    }
    try {
      await saveWindowLayout(invoke, next);
    } catch (error) {
      console.error("the window layout could not be applied", error);
      await loadStoredWindowLayout();
    }
    // S20: the window has taken — or refused — the choice, so what it is now is asked of the WINDOW. Writing
    // it above is what the reader asked for, and the two are only the same thing when the window manager
    // and the display agree, which is exactly what the report could not take for granted.
    await refreshWindowMaximized();
  }

  async function loadLibrary(): Promise<void> {
    libraryLoading = true;
    libraryError = null;
    try {
      entries = await invoke<LibraryEntry[]>("list_library");
    } catch (error) {
      const failure = failureReason(error);
      // S1: the raw text is the log's, and the screen shows the catalogue's sentence for the code.
      console.error("the library could not be read", failure.reason);
      libraryError = failure;
    } finally {
      libraryLoading = false;
    }
  }

  // R28 (#46). The listing is re-read while the application runs, because the facts it lists change on
  // their own: the tracker records a position every few seconds in the desktop process, so a document
  // gains its first record, moves through its pages, and reaches its last one without the reader touching
  // the interface. Reading it only at mount and after a scan made the screen look dead for as long as the
  // application was working — which is the defect this function exists to remove.
  //
  // It is deliberately NOT `loadLibrary`: that one raises the loading state, and "reading the library" may
  // only be said when there is nothing on screen yet. Raising it here would flash an empty grid over a
  // listing that is already there, once per interval.
  async function refreshLibrary(): Promise<void> {
    try {
      entries = await invoke<LibraryEntry[]>("list_library");
      libraryError = null;
    } catch (error) {
      // A failed re-read is reported where the first load's failure is reported, because it is the same
      // inability to read the library — and it clears on the next success, at most one interval away, so a
      // transient failure heals itself instead of leaving a listing that looks current and is not.
      const failure = failureReason(error);
      console.error("the library could not be re-read", failure.reason);
      libraryError = failure;
    }
  }

  async function loadFolders(): Promise<void> {
    foldersError = null;
    try {
      folders = await invoke<WatchedFolder[]>("watched_folders");
    } catch (error) {
      foldersError = String(error);
    }
  }

  /**
   * S7: asks the release manifest whether a newer version exists.
   *
   * Called on launch and by the Ajustes control, and it is the only automatic network call the interface
   * makes. A failure is a state, never a `console.error`: the machine may simply be offline, and the
   * sentence in Ajustes is where the reader can read it and act — a check that failed is also why the
   * capture harness (which fails on any console error) must keep answering this command in its fixtures.
   */
  async function checkForUpdate(): Promise<void> {
    if (updater === null) return;
    update = { kind: "checking" };
    try {
      update = checked(await updater.check());
    } catch (error) {
      // S1: the sentence comes from the catalogue's code; the plugin's own words go to the log. The
      // update channel exposes no cause (the plugin serializes every failure as text), so the state says
      // the generic phrase and this line keeps the detail findable.
      console.error("the update check failed", error);
      update = failed(error);
    }
  }

  /**
   * S7: installs the version the check offered and relaunches into it.
   *
   * The download's percentage is a state of its own, so the panel can say how far it got instead of
   * leaving the reader looking at "0.2.0 is available" as if the press had done nothing. A failure keeps
   * the reason, and the offer is gone with it — the next check starts from nothing.
   */
  async function installUpdate(): Promise<void> {
    const offered = update.kind === "available" ? update.offer : null;
    if (updater === null || offered === null) return;
    update = installing(offered, null);
    try {
      await updater.install((percent) => {
        update = installing(offered, percent);
      });
      await updater.relaunch();
    } catch (error) {
      console.error("the update could not be installed", error);
      update = failed(error);
    }
  }

  /** Asks until the answer is definitive; asking once turned a failure into a permanent claim (L63). */
  async function loadSuggestionCapability(): Promise<void> {
    if (detectorSettled(detector)) {
      return;
    }
    try {
      const view = await invoke<{ id: string; availability: string }>(
        "suggestion_detector",
      );
      detector = detectorBelief(view.availability);
    } catch {
      detector = detectorAfterFailure(detector);
    }
  }

  async function loadSuggestions(): Promise<void> {
    void loadSuggestionCapability();
    suggestionReadError = null;
    // A fresh read of the queue is a fresh answer about it, so it also supersedes the previous cycle's
    // sentence about a decision that was not recorded. That was the single state's old lifecycle — the read
    // cleared it — and keeping it would strand the reader on a failure sentence with the list still hidden.
    suggestionDecisionError = null;
    try {
      suggestions = await invoke<Suggestion[]>("list_suggestions");
    } catch (error) {
      suggestionReadError = String(error);
    }
  }

  /**
   * Reads the desktop's history of recently opened documents, exactly once per run.
   *
   * **Once, at startup, and never on the poll.** Every read registers what the history names, so a read per
   * tick would inflate `seen_count` for every document already waiting and re-walk an unchanged file — it
   * would be the interface inventing evidence that the reader opened something again. The queue itself is
   * re-read every interval, as it always was: what the store holds can change without the history changing
   * (a decision made, a document added elsewhere).
   *
   * A failure is a real answer and it is kept in `historyError`, where the suggestions screen shows it. It
   * is not a rejection dressed as an empty queue: nothing here clears the queue on failure, so a list that
   * could not be refreshed still renders what was already read.
   *
   * **The command's return value is deliberately dropped.** It is a `usize`, and that number is a diagnostic
   * of that pass — not the size of the queue: a path whose suggestion was already decided still spends one
   * unit of the pass's internal window and is counted as recorded even though the store leaves the row
   * untouched (T1b). A badge built from it would overcount, so the count the reader sees comes from
   * `list_suggestions`, which is the only thing that knows what is still pending. Invoking the command is
   * how the history gets INTO the queue; reading the queue is how the count is known.
   */
  async function observeRecentDocuments(): Promise<void> {
    try {
      await invoke("observe_recent_documents");
      historyError = null;
    } catch (error) {
      historyError = String(error);
    }
  }

  /**
   * The one way the queue is filled at startup: the history is read FIRST, and the queue second.
   *
   * The order is the whole point. A queue read before the history would draw the state that preceded this
   * run and then correct itself a moment later — and the reader would briefly be told there is nothing to
   * decide by a screen that had not yet asked.
   */
  async function loadSuggestionQueue(): Promise<void> {
    await observeRecentDocuments();
    await loadSuggestions();
  }

  /**
   * Records the reader's decision, and nothing decides for them.
   *
   * The order after a recorded decision matters: accepting has just put a document in the library, so
   * the listing is re-read **without** raising the loading state — the same silent path a change of
   * title uses — because flashing an empty grid over a listing that is already there would be worse
   * than the fraction of a second it saves. Either way the queue is re-read from the store, which is
   * the only thing that decides what is still pending.
   */
  /** Opens the folder that holds a suggested document, which is the only thing its path can do. */
  async function openSuggestionFolder(path: string): Promise<void> {
    const [settled] = await Promise.allSettled([
      invoke<OpenedFolder>("open_containing_folder", { path }),
    ]);
    const outcome = folderActionOutcome(settled);
    if (outcome.kind === "failed") {
      console.error("the folder could not be opened", outcome.message);
    }
  }

  async function decideSuggestion(id: number, accept: boolean): Promise<void> {
    suggestionDecisionError = null;
    deciding = true;
    const command = accept ? "accept_suggestion" : "discard_suggestion";
    const [settled] = await Promise.allSettled([invoke(command, { id })]);
    deciding = false;

    const outcome = suggestionOutcome(settled, id);
    if (outcome.kind === "failed") {
      suggestionDecisionError = outcome.message;
      return;
    }

    // The item leaves the list at once — the backend will refuse a second decision, so leaving it
    // visible would offer a promise the application cannot keep — and the store is asked again below.
    suggestions = withoutSuggestion(suggestions ?? [], outcome.id);
    if (accept) {
      await refreshLibrary();
    }
    await loadSuggestions();
  }

  async function scan(path: string): Promise<void> {
    // R22: a folder inside a watched one is watched already, and adding it again would scan the same
    // files twice. The scan is not attempted at all: the interface states the refusal in the reader's own
    // language, naming the folder that already covers the choice. The Rust side enforces the same rule,
    // because it is the truth, but its message can only be in English — two purposes, two statements of
    // the same rule.
    const covered = coveringFolder(folders ?? [], path);
    if (covered !== null) {
      refusal = { covered, candidate: path };
      return;
    }
    refusal = null;
    scanning = true;
    scanError = null;
    scanReport = null;
    try {
      scanReport = await invoke<ScanReport>("scan_folder", { folder: path });
      // A scan can add documents and record the folder it walked, so both views are refreshed.
      await Promise.all([loadLibrary(), loadFolders()]);
    } catch (error) {
      const failure = failureReason(error);
      console.error("the folder could not be scanned", failure.reason);
      scanError = failure;
    } finally {
      scanning = false;
    }
  }

  // The card's containing-folder action (L27, L30). Both sentences that used to render its outcome were
  // removed at the user's request, so there is no state to hold and no screen to update; what remains is
  // the decision the command's answer forces, which `folderActionOutcome` makes as a pure rule. A failure
  // is reported where the application reports failures that have no user state to carry them — the same
  // console the window actions use.
  async function openContainingFolder(entry: LibraryEntry): Promise<void> {
    const [settled] = await Promise.allSettled([
      invoke<OpenedFolder>("open_containing_folder", { path: entry.path }),
    ]);
    const outcome = folderActionOutcome(settled);
    if (outcome.kind === "failed") {
      console.error("the folder could not be opened", outcome.message);
    }
  }

  // The document the reader has open, or `null` when no reader is showing. It is the whole reader
  // switch: the screens and the navigation are hidden while it is set, and the reader pane takes their
  // place in the window's column.
  let reading = $state<LibraryEntry | null>(null);
  /**
   * The screen the open document was requested from (S17 of `odd/tasks/ui-0.3.0.md`).
   *
   * The shell is the only component that knows which screen a card was pressed on, so the origin is
   * captured here when the reader opens and handed to the reader — the reader must not guess it. Escape
   * returns to it: the owner's rule is *"se debe volver a la pagina Biblioteca o Inicio, dependiendo de
   * donde se haya abierto el lector"*.
   */
  let readingFrom = $state<ReaderOrigin>("library");

  /**
   * What the reader reports for the WINDOW's bar (S7–S9), or `null` when no reader is open.
   *
   * The bar belongs to the shell and the state behind its controls belongs to the reader, so this is the
   * one wire between them: `ReaderScreen` publishes, the shell stores, `WindowBar` draws. Nothing here
   * interprets the state — it is passed through untouched, which is what keeps the two from disagreeing.
   */
  let readerBar = $state<ReaderBar | null>(null);

  /** The bar the window draws: the reader's, and only while a reader is actually open. */
  const windowBar = $derived(reading === null ? null : readerBar);

  /** Stores what the reader published. A named function, so the reader's effect is not re-fed by it. */
  function publishReaderBar(bar: ReaderBar): void {
    readerBar = bar;
  }

  /** Leaves the reader, back to the screen it was opened from (S17). */
  function closeReader(origin: ReaderOrigin): void {
    reading = null;
    // D of R5: concentration ends with the reader. The reader restores the window as it goes, and this
    // forgets the state that drew no bar, so the next document opens with a bar.
    readerBar = null;
    // S17: the way out is a return, not merely a close. The view behind the reader is normally the origin
    // already, but it need not be — the tray can move the shell while a book is open — so the screen the
    // document came from is named here instead of being assumed to be the one left behind.
    selectScreen(origin);
  }

  // The card's open action (S1, S3): the document opens in mirk's own reader, which takes the window.
  // It no longer hands the file to the system's application — that reader is what 0.2.0 is — but the
  // handoff survives as the fallback a failed open offers, because a document this reader cannot lay
  // out must not become a document that cannot be opened at all.
  function openDocument(entry: LibraryEntry): void {
    // A bar left over from the previous document would name the wrong work for one frame.
    readerBar = null;
    // S17: which screen asked for this document, recorded from where the card was pressed.
    readingFrom = readerOrigin(view);
    reading = entry;
  }

  // The fallback, and the behaviour every open action had before the reader existed: the document goes
  // to the system's own application for it, at the page the reader last reached. The card renders no
  // outcome (L27, L30), so a failure is reported to the console.
  async function openWithSystemViewer(entry: LibraryEntry | null): Promise<void> {
    if (entry === null) return;
    reading = null;
    readerBar = null;
    const [settled] = await Promise.allSettled([
      invoke<OpenedDocument>("open_document", { id: entry.id }),
    ]);
    const outcome = documentActionOutcome(settled);
    if (outcome.kind === "failed") {
      console.error("the document could not be opened", outcome.message);
    }
  }

  // R27: removing a watch now takes that folder's documents out of the library with it, so the click no
  // longer removes anything — it asks the store what the removal would do, and the modal says so. A plan
  // that comes back empty means the folder is already gone (another window, an edited database): there is
  // nothing to confirm, so the list is re-read and the answer is corrected rather than announced.
  async function askRemoval(id: number): Promise<void> {
    foldersError = null;
    try {
      const plan = await invoke<FolderRemoval | null>("folder_removal", { id });
      if (plan === null) {
        await loadFolders();
        return;
      }
      removal = plan;
    } catch (error) {
      foldersError = String(error);
    }
  }

  // The removal takes documents with it, so both views are refreshed: the folder list that named it and
  // the library it emptied. The modal is closed before the call rather than after, so a failure cannot
  // leave a stale confirmation on screen over a store that has already changed.
  async function confirmRemoval(): Promise<void> {
    const pending = removal;
    if (pending === null) {
      return;
    }
    removal = null;
    removing = true;
    try {
      await invoke("remove_folder", { id: pending.folder.id });
      await Promise.all([loadFolders(), loadLibrary()]);
    } catch (error) {
      foldersError = String(error);
    } finally {
      removing = false;
    }
  }

  // R24: opening a watched folder opens the folder *itself*, which is why it is not
  // `open_containing_folder` — that one opens the folder containing a document.
  async function openFolder(path: string): Promise<void> {
    try {
      await invoke("open_folder", { path });
    } catch (error) {
      // Nowhere on this screen to report it, and failing to open a folder is a program error rather
      // than user state, so it goes to the console instead of being discarded.
      console.error("the folder could not be opened", error);
    }
  }

  function selectScreen(next: Screen): void {
    view = { kind: "screen", screen: next };
    window.location.hash = hashForScreen(next);
  }

  // S8 of `odd/tasks/suggestions-screen.md`: the queue is reached from Biblioteca, and it is a view
  // of its own with a hash like every other destination — so Back returns to the library and a reload
  // lands on the queue instead of dropping it. The bar keeps marking Biblioteca (L72's rule): the
  // queue is part of the library's business, not a fourth destination.
  function openSuggestions(): void {
    const next: View = { kind: "suggestions" };
    view = next;
    window.location.hash = hashForView(next);
  }

  // B2: a carousel's button opens that category's full list on a screen of its own.
  function selectCategory(category: HomeCategory): void {
    const next: View = { kind: "category", category };
    view = next;
    window.location.hash = hashForView(next);
  }

  // R43/S2: Ajustes' rows open a sub-screen that is a view of its own, so a reload lands there and
  // Back returns to the index, exactly as a category does against Inicio.
  function openSettingsSection(section: SettingsSection): void {
    const next: View = { kind: "settings", section };
    view = next;
    window.location.hash = hashForView(next);
  }

  // S4: the double click on the top bar and the maximise control are one gesture with two triggers, so
  // both call this. It switches the stored layout rather than a geometry of its own, which is what keeps
  // the gesture, the button and the option selected in Ajustes → Ventana from disagreeing. Which way it
  // toggles is the WINDOW's state (S20): a window that is really full screen comes back to the preset, and
  // anything else — including a state that has not arrived — asks for full screen, which is the only thing
  // the unpressed drawing can mean.
  async function toggleWindowLayout(): Promise<void> {
    await chooseWindowLayout(maximized === true ? lastPreset : "auto");
  }

  // Window chrome actions are fire-and-forget: the top bar has nowhere to render an error, and a
  // failed window operation is a program error rather than user state. It goes to the console
  // instead of being silently discarded.
  async function runWindowAction(control: WindowControl): Promise<void> {
    if (!inTauri) {
      return;
    }
    // S4: the maximise control is not a window command of its own — it chooses the same stored layout
    // Ajustes → Ventana does, so the button, the window size and the selected option cannot disagree.
    if (control.action === "maximize") {
      await toggleWindowLayout();
      return;
    }
    try {
      await invoke(control.command);
    } catch (error) {
      console.error(`window action ${control.action} failed`, error);
    }
  }

  // Pressing the top bar starts moving the undecorated window. This is an application command, not
  // Tauri's drag-region attribute, so a double-click has nowhere to go (A2).
  async function startDrag(): Promise<void> {
    if (!inTauri) {
      return;
    }
    try {
      await invoke("start_drag");
    } catch (error) {
      console.error("window drag failed", error);
    }
  }

  // A new screen starts at its own top, never at the scroll position the previous one left behind.
  //
  // The user's report, and it is the whole rule: *"si se ha hecho scroll en una pantalla y luego se
  // navega a otra, esta nueva pantalla no resetea el scroll, permanece con el scroll ya desplazado y
  // esto es muy molesto"*. The shell has ONE scrolling container — the screen between the top bar and
  // the navbar — so its `scrollTop` outlives the screen that filled it unless something resets it.
  //
  // It lives on `view` rather than on the three navigation functions because `view` is the single place
  // every way of moving ends up: the navbar, a card that opens a category, a settings row, the tray's
  // own request, and the hash listener that answers Back and Forward. An effect runs AFTER the DOM has
  // been updated with the new screen, so the reset lands on the new content rather than on the old one.
  function resetScroll(): void {
    if (scroller !== null) {
      scroller.scrollTop = 0;
    }
  }

  // L15: full screen is read from farther away, so the interface is drawn on a larger root. It is one
  // value and not a dozen per-component overrides: the token layer is written in `rem`, so this scales
  // the type, the spacing, the control heights and the sidebar together and they cannot drift apart.
  $effect(() => {
    const size = `${interfaceFontSize(windowLayout)}px`;
    if (typeof document === "undefined") {
      return;
    }
    const root = document.documentElement;
    root.style.fontSize = size;
    return () => {
      root.style.fontSize = "";
    };
  });

  $effect(() => {
    // Reading `view` is what subscribes this effect to navigation; every navigation replaces it.
    void view;
    resetScroll();
  });

  onMount(() => {
    view = viewFromHash(window.location.hash);
    const sync = (): void => {
      view = viewFromHash(window.location.hash);
    };
    window.addEventListener("hashchange", sync);

    // S20: the window can change size under the interface — the compositor maximizing or unmaximizing it, a
    // preset being applied — so the measurement is kept current rather than taken once at launch. Every
    // resize re-asks the process too, because the gestures that change the maximize state are exactly the
    // ones that resize the webview; a window whose width changed and whose state was not re-asked would go on
    // drawing the arrangement the old facts allowed.
    const onWindowResize = (): void => {
      windowWidth = measureWindowWidth();
      if (inTauri) {
        void refreshWindowMaximized();
      }
    };
    window.addEventListener("resize", onWindowResize);

    // R12: the tray's settings entry is native and cannot reach a screen by itself, so the desktop
    // process asks the interface to navigate. The request names a screen and the interface answers by
    // writing the same hash the navbar writes, so a tray click and a navbar click land on the same
    // screen through the same path — the hash listener above is what actually moves. A request that
    // names no screen is ignored rather than guessed at: it comes from outside the interface.
    let stopListening: Unlisten | null = null;
    let stopLayoutChanges: Unlisten | null = null;
    let stopLibraryRefresh: (() => void) | null = null;
    let cancelled = false;

    // R31: a card can name a document on any screen, including the category screen, which is not
    // given a screen-level callback. The change is announced instead, and the owner of the listing
    // re-reads it here, so a saved title appears everywhere at once rather than waiting for the
    // refresh interval. The listener is removed with the rest on unmount.
    const onLibraryChanged = (): void => {
      void refreshLibrary();
    };
    window.addEventListener(LIBRARY_CHANGED_EVENT, onLibraryChanged);

    if (inTauri) {
      void loadStoredLanguage();
      void loadStoredWindowLayout();
      void loadStoredWindowPreset();
      // S20: and the window's own state, which is the fact the maximize control is drawn from. It is asked
      // here rather than derived from the layout just read, because the two can disagree — that disagreement
      // is the defect this read exists to make visible.
      void refreshWindowMaximized();
      void loadLibrary();
      void loadFolders();
      // S7: the update check runs once, when the window opens, and it is started here rather than by a
      // screen because the mark it can raise belongs to the Ajustes index. Nothing is downloaded until
      // the reader asks for it in Aplicación.
      updater = desktopUpdater();
      void checkForUpdate();
      // S10/T2: the history is read once, before the first queue read, and never again this run.
      void loadSuggestionQueue();
      // R28: the same interval keeps the listing current, and it starts with the application rather than
      // with a screen, because the listing is what the screens receive. Outside the shell there is no store
      // to re-read, so the clock does not start.
      stopLibraryRefresh = startLibraryRefresh(() => {
        void refreshLibrary();
        // The queue fills itself in the desktop process, so the same interval is what keeps the
        // section current — otherwise a document the reader opened in their viewer would sit unseen
        // until something else happened to re-read it. Only the QUEUE is re-read here: the history was
        // read once at startup, because asking again would register the same files a second time.
        void loadSuggestions();
      });
      void listen<string>(OPEN_SCREEN_EVENT, (screen) => {
        if (isScreen(screen)) {
          window.location.hash = hashForScreen(screen);
        }
      })
        .then((stop) => {
          // The listener may arrive after the screen is already gone; stopping it then is still owed.
          if (cancelled) {
            stop();
          } else {
            stopListening = stop;
          }
        })
        .catch((error) => {
          // A listener that never arrives is a real failure, not a detail: the tray's settings entry
          // would then do nothing at all. This went unnoticed until the user clicked that entry,
          // because an unhandled rejection is silent — the permission the core event API needs was
          // missing, and nothing anywhere said so. Reported, never dropped.
          console.error("the tray's screen requests will not be received", error);
        });
      // S2/T3: the window's own gesture can change the stored layout behind the interface — dragging it
      // out of full screen unmaximises it, and the desktop process rewrites the layout to the reader's
      // preset. It announces the key and the store is re-read here rather than the payload being
      // trusted: what the store says is the one fact the window, Ajustes and the grid can agree on.
      void listen<string>(WINDOW_LAYOUT_CHANGED_EVENT, (layout) => {
        // A key this build does not know is ignored rather than guessed at: it comes from outside the
        // interface, and full screen is not a preset to come back to.
        if (isWindowLayout(layout) && layout !== "auto") {
          lastPreset = layout;
        }
        void loadStoredWindowLayout();
        // S20: the layout and the window's own state moved together, so both are re-read. The event is the
        // process saying it corrected the window, and the control must not go on reporting the state the
        // correction replaced.
        void refreshWindowMaximized();
      })
        .then((stop) => {
          if (cancelled) {
            stop();
          } else {
            stopLayoutChanges = stop;
          }
        })
        .catch((error) => {
          // Same failure as the tray's requests, and the same consequence: without this listener the
          // interface keeps drawing the layout the window has already left.
          console.error("the window layout changes will not be received", error);
        });
    } else {
      // Outside the shell there is nothing to ask, and saying the library is empty would be a lie.
      libraryLoading = false;
    }

    return () => {
      cancelled = true;
      window.removeEventListener("hashchange", sync);
      window.removeEventListener("resize", onWindowResize);
      window.removeEventListener(LIBRARY_CHANGED_EVENT, onLibraryChanged);
      stopListening?.();
      stopLayoutChanges?.();
      stopLibraryRefresh?.();
    };
  });
</script>

<div
    class="app"
    style:--grid-columns={gridColumns(windowLayout)}
    style:--grid-card-min={`${gridCardMinimum(windowLayout)}px`}
  >
  <!-- L4: the light the glass is made of. Two soft blooms and a whisper of sheen, behind everything and
       never interactive; the panes above blur it, so the interface reads as layered rather than painted. -->
  <div class="aurora" aria-hidden="true"></div>

  <!-- S8: concentration draws no chrome at all, and the bar is chrome. Its reader owns the state (and the
       window's fullscreen), so the shell only obeys what it was told. -->
  {#if windowBar === null || !windowBar.concentrating}
    <WindowBar
      {t}
      {inTauri}
      {maximized}
      reader={windowBar}
      onAction={runWindowAction}
      onDrag={startDrag}
      onToggle={toggleWindowLayout}
    />
  {/if}

  <!-- The shell's body is what the layout arranges: a column (screen, then bottom bar) in a window, a
       row (sidebar, then screen) in full screen. It is the same screen element either way, so the
       listing keeps its state and its scroll container while the navigation changes place. -->
  <div class="body" class:side={sidebar} class:reading={reading !== null}>
    {#if sidebar}
      <Navbar mode="side" screen={navbarScreen(view)} {t} onSelect={selectScreen} />
    {/if}

    <main bind:this={scroller}>
    {#if !inTauri}
      <p class="state">{t("app.outsideTauri")}</p>
    {/if}

    {#if view.kind === "screen" && view.screen === "home"}
      <HomeScreen
        {entries}
        inFlight={libraryInFlight}
        error={libraryError}
        {locale}
        {t}
        onOpenFolder={openContainingFolder}
        onOpenDocument={openDocument}
        onOpenCategory={selectCategory}
        onNavigate={selectScreen}
        layout={windowLayout}
      />
    {:else if view.kind === "screen" && view.screen === "library"}
      <LibraryScreen
        {entries}
        inFlight={libraryInFlight}
        error={libraryError}
        locale={locale}
        layout={windowLayout}
        {t}
        onOpenFolder={openContainingFolder}
        onOpenDocument={openDocument}
        onResetScroll={resetScroll}
        suggestionsCount={suggestions === null ? null : suggestions.length}
        onOpenSuggestions={openSuggestions}
      />
    {:else if view.kind === "suggestions"}
      <!-- S1 of `odd/tasks/suggestions-screen.md`: the queue on a screen of its own, reached by hash like
           every other view. It is not a navbar entry: the bar keeps marking Biblioteca while it is open,
           because that is where it is entered from (`navbarScreen`). -->
      <SuggestionsScreen
        {suggestions}
        readError={suggestionReadError}
        decisionError={suggestionDecisionError}
        {historyError}
        {detector}
        {deciding}
        {locale}
        layout={windowLayout}
        {t}
        onDecide={decideSuggestion}
        onOpenFolder={openSuggestionFolder}
        onResetScroll={resetScroll}
        onBack={() => selectScreen("library")}
      />
    {:else if view.kind === "settings" && view.section === "library"}
      <SettingsLibraryScreen
        {folders}
        {foldersError}
        {t}
        {scanning}
        {scanReport}
        {scanError}
        onScan={scan}
        onOpenFolder={openFolder}
        {removal}
        onAskRemoval={askRemoval}
        onConfirmRemoval={confirmRemoval}
        onCancelRemoval={() => (removal = null)}
        {refusal}
        onCloseRefusal={() => (refusal = null)}
        {inTauri}
        onBack={() => selectScreen("settings")}
      />
    {:else if view.kind === "settings" && view.section === "window"}
      <SettingsWindowScreen
        layout={windowLayout}
        {t}
        onLayout={chooseWindowLayout}
        onBack={() => selectScreen("settings")}
      />
    {:else if view.kind === "settings"}
      <SettingsAppScreen
        {locale}
        {t}
        version={__APP_VERSION__}
        onLocale={chooseLocale}
        onBack={() => selectScreen("settings")}
        {update}
        onCheck={checkForUpdate}
        onInstall={installUpdate}
      />
    {:else if view.kind === "screen" && view.screen === "settings"}
      <SettingsScreen {t} onOpenSection={openSettingsSection} updateAvailable={updateWaiting} />
    {:else if view.kind === "category"}
      <CategoryScreen
        category={view.category}
        {entries}
        inFlight={libraryInFlight}
        error={libraryError}
        {locale}
        {t}
        onOpenFolder={openContainingFolder}
        onOpenDocument={openDocument}
        onBack={() => selectScreen("home")}
      />
    {/if}
  </main>

  <!-- A category list belongs to Inicio and a settings sub-screen belongs to Ajustes, so the navbar
       keeps the parent screen marked while the reader is inside one, rather than marking nothing. -->
    {#if !sidebar}
      <Navbar mode="bottom" screen={navbarScreen(view)} {t} onSelect={selectScreen} />
    {/if}
  </div>

  {#if reading !== null}
    <!-- The reader takes the window (S3). The screens and the navigation are hidden rather than
         unmounted, so the listing keeps its scroll position and nothing is rebuilt on the way out; the
         window bar above stays, because the window is undecorated and that bar is the only way to
         move or close it. -->
    <div class="reading-pane">
      <ReaderScreen
        entry={reading}
        {t}
        origin={readingFrom}
        onClose={closeReader}
        onFallback={() => void openWithSystemViewer(reading)}
        onBar={publishReaderBar}
      />
    </div>
  {/if}
</div>

<style>
  /* The window is a phone shape chosen from Ajustes → Ventana (S2), and the layout fills it exactly:
     the top bar and the navbar stay put and only the screen between them scrolls. `--grid-columns` is
     the layout published to the document grid; the canvas, the font and the base type live in
     `styles/tokens.css`, which is the single place a theme is decided. */
  /* While a document is open the shell's body is hidden and the reader takes its place in the same
     column, so the window bar keeps the height it always had. */
  .body.reading {
    display: none;
  }

  .reading-pane {
    flex: 1;
    min-height: 0;
    display: flex;
    overflow: hidden;
  }

  .app {
    position: relative;
    height: 100vh;
    display: flex;
    flex-direction: column;
    background: var(--canvas);
  }

  .aurora {
    position: absolute;
    inset: 0;
    z-index: 0;
    pointer-events: none;
    background:
      radial-gradient(48rem 32rem at 88% -8%, rgba(230, 163, 201, 0.14), transparent 62%),
      radial-gradient(44rem 30rem at -12% 18%, rgba(140, 126, 224, 0.16), transparent 65%),
      radial-gradient(38rem 26rem at 46% 112%, rgba(126, 112, 200, 0.12), transparent 62%),
      radial-gradient(30rem 14rem at 50% -4%, rgba(255, 255, 255, 0.035), transparent 70%),
      linear-gradient(180deg, rgba(255, 255, 255, 0.022), transparent 28%);
  }

  /* The aurora is positioned, so the shell's own layers are lifted above it explicitly. */
  .app > :global(header),
  .app > .body {
    position: relative;
    z-index: 1;
  }

  /* The body owns the room under the top bar. A window stacks the screen above the bottom bar, which is
     why the bar needs no fixed positioning (S2); full screen turns the same box into a row, with the
     sidebar taking its own width from the screen (S3). */
  .body {
    flex: 1 1 auto;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .body.side {
    flex-direction: row;
  }

  .state {
    margin: 0 0 var(--space-3);
    color: var(--fg-muted);
    font-size: var(--text-sm);
  }

  main {
    flex: 1 1 auto;
    min-height: 0;
    /* A row's second child must be allowed to be narrower than its content, or a wide listing would
       push the sidebar off the window instead of scrolling inside itself. */
    min-width: 0;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    /* R6 (L22): the layout padding was too generous for a phone-width window, so it is reduced here
       and in the screens and cards together rather than one place at a time. The top value is the
       exception and went up, not down: the user found each screen's own heading too close to the
       window bar (L23), and this is the one place that spacing can be stated for every screen. */
    padding: var(--space-4) var(--space-4) var(--space-4);
  }

  /* The scroll container of a dark canvas: a hairline under the top bar is the only edge it needs,
     and the overscroll bounce must not paint a light strip over the canvas. */
  main::-webkit-scrollbar {
    width: 0;
  }
</style>
