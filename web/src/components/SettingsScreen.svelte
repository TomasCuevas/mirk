<script lang="ts">
  import type { Translate } from "../lib/i18n";
  import {
    settingsSectionSummary,
    settingsSectionTitle,
    settingsSections,
    type SettingsSection,
  } from "../lib/screens";

  let {
    t,
    onOpenSection,
    updateAvailable,
  }: {
    t: Translate;
    /** Opens one sub-screen. App wires it to the hash, so the choice is addressable (R43/S2). */
    onOpenSection: (section: SettingsSection) => void;
    /**
     * S7 of `odd/tasks/ci-and-release.md`: whether a newer version is waiting in Aplicación.
     *
     * The notice opens once per version, so after a refusal this mark is the only trace left. It sits on
     * the Aplicación card, which is where the decision lives.
     */
    updateAvailable: boolean;
  } = $props();
</script>

<!--
  S1 of `odd/tasks/ui-0.3.0.md`. Ajustes is an INDEX of three cards, one per kind of setting: an icon, a
  name and ONE line saying what lives inside. The owner's words: "Tienes que volver a mostrar tarjetas
  que naveguen hacia la subpantalla de ajustes de esa seccion. Cada card debe tener un icono, un titulo
  y una breve descripcion".

  There is no intro paragraph and no fourth section: Lectura is gone (S2), because the provider of a
  reading position is not a decision the reader makes.

  The whole card is the target, not a link at its end: a person chooses a section, so the thing they aim
  at is the thing they are reading.
-->
<section class="screen">
  <h1>{t("settings.heading")}</h1>

  <ul class="cards">
    {#each settingsSections as section (section)}
      <li>
        <button type="button" class="card" onclick={() => onOpenSection(section)}>
          <!-- S3 of `odd/tasks/desktop-chrome.md`: one drawing per section, in the navigation's hand.
               Decorative: the card's own name is what a screen reader reads. -->
          <span class="icon" aria-hidden="true">
            <svg
              viewBox="0 0 24 24"
              width="20"
              height="20"
              fill="none"
              stroke="currentColor"
              stroke-width="1.4"
              stroke-linecap="round"
              stroke-linejoin="round"
              aria-hidden="true"
              focusable="false"
            >
              {#if section === "library"}
                <path d="M4.6 5.2h3.6v13.6H4.6z" />
                <path d="M9.8 5.2h3.6v13.6H9.8z" />
                <path d="m15.1 6.3 3.5-.7 2.2 12.9-3.5.6z" />
              {:else if section === "window"}
                <rect x="4.4" y="5.4" width="15.2" height="13.2" rx="1.8" />
                <path d="M4.4 9.6h15.2" />
                <path d="M8.6 9.6v9" />
              {:else}
                <circle cx="12" cy="12" r="7.4" />
                <path d="M4.6 12h14.8" />
                <path d="M12 4.6c2 2.2 3 4.7 3 7.4s-1 5.2-3 7.4c-2-2.2-3-4.7-3-7.4s1-5.2 3-7.4z" />
              {/if}
            </svg>
          </span>

          <span class="text">
            <span class="name">
              {settingsSectionTitle(section, t)}
              {#if section === "app" && updateAvailable}
                <!-- S7: a mark, not a modal, announced rather than decorative — a dot that only exists
                     visually says nothing to a screen reader, and "there is a newer version" is the
                     whole message. -->
                <span class="waiting" role="img" aria-label={t("settings.update.dot")}></span>
              {/if}
            </span>
            <span class="summary">{settingsSectionSummary(section, t)}</span>
          </span>

          <svg
            class="chevron"
            viewBox="0 0 16 16"
            width="16"
            height="16"
            fill="none"
            stroke="currentColor"
            stroke-width="1.6"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
            focusable="false"
          >
            <path d="M6 3.5l4.5 4.5L6 12.5" />
          </svg>
        </button>
      </li>
    {/each}
  </ul>
</section>

<style>
  .screen {
    display: flex;
    flex-direction: column;
    gap: 1rem;
  }

  h1 {
    margin: 0;
  }

  .cards {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 0.6rem;
  }

  /* One card per section, the same shape the sub-screens use for their own blocks: the index and its
     contents read as one family instead of as a menu bolted onto a form. */
  .card {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 0.75rem;
    width: 100%;
    box-sizing: border-box;
    min-height: 5.375rem;
    padding: 0.75rem 0.75rem 0.75rem 0.8rem;
    background: var(--surface);
    border: 1px solid var(--line);
    border-radius: var(--r-lg);
    font: inherit;
    text-align: left;
    color: var(--fg);
    cursor: pointer;
    transition:
      background var(--fast) var(--ease),
      border-color var(--fast) var(--ease);
  }

  .card:hover {
    background: var(--surface-1);
    border-color: var(--line-strong);
  }

  /* The icon sits in its own tile so three cards of unequal title length still align on one edge. */
  .icon {
    display: grid;
    place-items: center;
    width: 2.375rem;
    height: 2.375rem;
    border-radius: var(--r-md);
    border: 1px solid var(--line);
    background: var(--surface-1);
    color: var(--brand);
  }

  .text {
    display: flex;
    flex-direction: column;
    gap: 0.125rem;
    min-width: 0;
  }

  .name {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
    font-size: var(--text-base);
    font-weight: var(--weight-semibold);
    color: var(--fg);
  }

  .summary {
    font-size: var(--text-xs);
    color: var(--fg-muted);
  }

  .chevron {
    color: var(--fg-subtle);
    transition: transform var(--fast) var(--ease), color var(--fast) var(--ease);
  }

  .card:hover .chevron {
    transform: translateX(2px);
    color: var(--fg);
  }

  /* The mark: the shell's accent for a chosen thing, small enough to ignore and large enough not to. */
  .waiting {
    width: 0.375rem;
    height: 0.375rem;
    flex: none;
    border-radius: 50%;
    background: var(--brand);
    box-shadow: 0 0 0 3px var(--brand-mid-soft, rgba(196, 122, 168, 0.18));
  }

  @media (min-width: 52rem) {
    /* Two columns once there is room: three cards stretched across 1000 px read as a list of banners,
       not as an index. */
    .cards {
      display: grid;
      grid-template-columns: repeat(2, minmax(0, 1fr));
      gap: 0.75rem;
    }

    .card {
      min-height: 6.5rem;
    }
  }
</style>
