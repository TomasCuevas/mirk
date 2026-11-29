import { describe, expect, it } from "vitest";
import { catalogues, isLocale, translate, type Catalogue } from "./i18n";

describe("the Spanish catalogue", () => {
  // R3 (L22). The user asked for "Ajustes" because it is shorter than "Configuración", and it has to
  // be the word in both places the screen is named — the navbar entry and the screen's own heading —
  // or the two disagree with each other.
  it("names the settings screen 'Ajustes' in the navbar and in its heading", () => {
    const t = translate("es");

    expect(t("nav.settings")).toBe("Ajustes");
    expect(t("settings.heading")).toBe("Ajustes");
  });
});

/**
 * L52: the Spanish catalogue speaks with one voice.
 *
 * The interface's Spanish was written in two registers: the first strings address the reader with
 * voseo (the maintainer's own voice), and everything added since uses the neutral register —
 * impersonal, or "usted". A product that ships Spanish cannot address one reader two ways, so the
 * neutral register is the rule and the informal forms are banned from the catalogue. The guard reads
 * the VALUES, not the keys, so the next string somebody adds is checked the moment it lands.
 *
 * The forms are grouped by the shape they take, because the shapes are not interchangeable. A verb
 * form or a pronoun announces the register wherever it appears; an informal imperative is spelled
 * like the same verb's third person and can only be recognised where a command lives — opening a
 * sentence. "Acá" and "renglón" are NOT here: they are regional words, not a register, and this
 * project's reader is Rioplatense.
 */
describe("the Spanish catalogue speaks with one voice", () => {
  // The voseo forms this catalogue can plausibly contain: the present indicative endings (-ás/-és/-ís),
  // the preterite (-aste/-iste), and the second-person pronoun that states the register outright. The
  // list is explicit rather than a pattern like `\w+ás`, because "además" is a neutral adverb a broad
  // ending-matching rule would wrongly reject.
  const voseo = ["volvés", "fijaste", "elegiste", "debés", "podés", "tenés", "tú"] as const;

  // A different shape: possession and the prepositional pronoun. "tu biblioteca" claims the reader's
  // library, and "por ti" names the reader with no verb at all.
  const informalPronouns = ["tu", "tus", "ti", "tuyo", "tuya", "tuyos", "tuyas"] as const;

  // A third shape: the informal imperative. "Escanea una carpeta" is spelled like the third person of
  // the same verb, so an ending cannot give it away — but a command opens a sentence, and a descriptive
  // third person ("mirk mira por dentro", "nunca copia ni mueve nada") does not sit there.
  const informalImperatives = [
    "escanea", "agrega", "añade", "selecciona", "elige", "abre", "arrastra", "marca",
    "quita", "cambia", "guarda", "escribe", "usa", "pulsa", "busca", "cierra", "mueve",
    "activa", "desactiva", "confirma", "introduce", "pega", "copia", "acepta", "deja",
    "borra", "cancela", "actualiza", "recarga",
  ] as const;

  // A letter boundary, not `\b`: JavaScript's `\w` is ASCII-only, so `\b` treats the accented "é"/"ú"
  // at the end of these forms as non-word characters and would fail to see a word boundary after them.
  // `\p{L}` knows about accents. The `i` flag lets a sentence-opening imperative be written capitalised.
  function containsForm(value: string, form: string): boolean {
    return new RegExp(`(?<!\\p{L})${form}(?!\\p{L})`, "iu").test(value);
  }

  // Where an imperative is honest about being one: only at the start of a sentence. Leading punctuation
  // ("¿", "¡", an opening quote) is peeled off first so "¿Escanea…?" is still seen.
  function opensWithForm(value: string, form: string): boolean {
    const sentences = value.split(/(?<=[.!?…])\s+/u);
    return sentences.some((sentence) => {
      const stripped = sentence.replace(/^[^\p{L}]+/u, "");
      return new RegExp(`^${form}(?!\\p{L})`, "iu").test(stripped);
    });
  }

  function offendersIn(catalogue: Catalogue): string[] {
    return Object.entries(catalogue).flatMap(([key, value]) => {
      const forms = [
        ...[...voseo, ...informalPronouns].filter((form) => containsForm(value, form)),
        ...informalImperatives.filter((form) => opensWithForm(value, form)),
      ];
      return forms.map((form) => `${key}: "${value}" uses "${form}"`);
    });
  }

  it("never addresses the reader in the informal second person", () => {
    expect(offendersIn(catalogues.es)).toEqual([]);
  });

  // The scan reads values, so the day somebody adds a string in the informal voice it is an offender
  // without anyone remembering to extend this test. The neutral rewrite on the same verb is left
  // alone, and so is "acá": this is a register rule, not a dialect rule.
  it("catches a future informal string and leaves its neutral twin", () => {
    expect(
      offendersIn({
        "future.informal": "Escanea tu carpeta para tus documentos acá.",
        "future.neutral": "Escanee su carpeta para sus documentos acá.",
      }),
    ).toEqual([
      'future.informal: "Escanea tu carpeta para tus documentos acá." uses "tu"',
      'future.informal: "Escanea tu carpeta para tus documentos acá." uses "tus"',
      'future.informal: "Escanea tu carpeta para tus documentos acá." uses "escanea"',
    ]);
  });
});

/**
 * S11 of `odd/tasks/suggestions-screen.md`: every word the suggestions screen adds lives in the catalogue,
 * in both languages — and with the same placeholders, because a Spanish sentence that forgot `{message}`
 * would drop the only thing that says what went wrong, and one that forgot `{query}` would state a search
 * nobody made.
 *
 * The keys the screen reuses — `suggestion.heading`, `suggestion.error`, `library.count`, `library.page` —
 * are already covered by their own files' checks and are deliberately not repeated here: one queue, one way
 * of describing it. `suggestion.readError` IS listed: it is the sentence this screen needed that the panel
 * never had, because the panel and the screen used to share one sentence for two different failures.
 */
describe("the suggestions screen's words", () => {
  const keys = [
    "suggestions.filterLabel",
    "suggestions.filterPlaceholder",
    "suggestions.sortLabel",
    "suggestions.sort.recent",
    "suggestions.sort.oldest",
    "suggestions.sort.title",
    "suggestions.countAll",
    "suggestions.pagination",
    "suggestions.noMatches",
    "suggestions.historyError",
    "suggestion.readError",
  ] as const;

  function placeholders(value: string): string[] {
    return [...value.matchAll(/\{(\w+)\}/g)].map((match) => match[1] ?? "").sort();
  }

  it("exists in both catalogues, and is not the key standing in for a word", () => {
    for (const key of keys) {
      expect(catalogues.en[key], key).toBeTruthy();
      expect(catalogues.es[key], key).toBeTruthy();
      expect(catalogues.en[key], key).not.toBe(key);
      expect(catalogues.es[key], key).not.toBe(key);
      expect(catalogues.es[key], key).not.toBe(catalogues.en[key]);
    }
  });

  it("carries the same placeholders in both languages", () => {
    for (const key of keys) {
      expect(placeholders(catalogues.es[key]), key).toEqual(placeholders(catalogues.en[key]));
    }
  });
});

describe("the languages this build knows", () => {
  // The list is the type's own source, so the check cannot drift from `Locale`. It exists because a
  // locale arrives from outside the interface — the store, which the desktop process also writes —
  // and an unknown value must be refused rather than rendered as keys with no words behind them.
  it("accepts the languages it ships and refuses everything else", () => {
    expect(isLocale("en")).toBe(true);
    expect(isLocale("es")).toBe(true);

    expect(isLocale("de")).toBe(false);
    expect(isLocale("")).toBe(false);
    expect(isLocale(undefined)).toBe(false);
    expect(isLocale(3)).toBe(false);
  });
});

/**
 * S7 of `odd/tasks/ci-and-release.md`: the update check's words, in both languages and with the same
 * placeholders. A Spanish sentence that forgot `{version}` would offer an update without naming which
 * one; one that forgot `{reason}` would say the check failed without saying why.
 */
describe("the update check's words", () => {
  const keys = [
    "settings.update.heading",
    "settings.update.hint",
    "settings.update.idle",
    "settings.update.checking",
    "settings.update.current",
    "settings.update.available",
    "settings.update.installing",
    "settings.update.installingUnknown",
    "settings.update.failed",
    "settings.update.check",
    "settings.update.install",
    "settings.update.dot",
  ] as const;

  function placeholders(value: string): string[] {
    return [...value.matchAll(/\{(\w+)\}/g)].map((match) => match[1] ?? "").sort();
  }

  it("exists in both catalogues, and is not the key standing in for a word", () => {
    for (const key of keys) {
      expect(catalogues.en[key], key).toBeTruthy();
      expect(catalogues.es[key], key).toBeTruthy();
      expect(catalogues.en[key], key).not.toBe(key);
      expect(catalogues.es[key], key).not.toBe(key);
      expect(catalogues.es[key], key).not.toBe(catalogues.en[key]);
    }
  });

  it("carries the same placeholders in both languages", () => {
    for (const key of keys) {
      expect(placeholders(catalogues.es[key]), key).toEqual(placeholders(catalogues.en[key]));
    }
  });
});

/**
 * S1–S5 of `odd/tasks/error-phrases.md`: Mirk translates a failure's cause into its own sentence.
 *
 * The table below is the catalogue's closed list, copied literally from the spec — the owner approved
 * these sentences word for word, so a reworded string is a defect, not a translation choice. Driving
 * the WHOLE table (not a sample) is the point: a code whose Spanish was dropped, or whose sentence was
 * paraphrased, fails here rather than in front of the person reading an error.
 */
describe("the error phrases", () => {
  const table = [
    {
      code: "folder-permission",
      es: "Mirk no tiene permiso para leer esa carpeta.",
      en: "Mirk does not have permission to read that folder.",
    },
    {
      code: "folder-missing",
      es: "Esa carpeta ya no está en su ruta.",
      en: "That folder is no longer at its path.",
    },
    {
      code: "folder-covered",
      es: "Ya la cubre otra carpeta vigilada: no hace falta agregarla.",
      en: "Another watched folder already covers it.",
    },
    {
      code: "folder-contains-covered",
      es: "Adentro hay una carpeta que ya se vigila: hay que quitarla primero.",
      en: "It contains a folder that is already watched. Remove that one first.",
    },
    {
      code: "folder-not-a-directory",
      es: "Eso es un archivo, no una carpeta.",
      en: "That is a file, not a folder.",
    },
    {
      code: "folder-unreadable",
      es: "No se pudo leer el contenido de la carpeta.",
      en: "The folder's contents could not be read.",
    },
    {
      code: "disk-full",
      es: "No queda espacio en el disco.",
      en: "The disk is full.",
    },
    {
      code: "disk-read-only",
      es: "El disco está en sólo lectura.",
      en: "The disk is read-only.",
    },
    {
      code: "document-missing",
      es: "El archivo ya no está en esa carpeta.",
      en: "The file is no longer in that folder.",
    },
    {
      code: "document-permission",
      es: "No tiene permiso para abrir el archivo.",
      en: "You don't have permission to open the file.",
    },
    {
      code: "document-corrupt",
      es: "El PDF está dañado y no se pudo abrir.",
      en: "The PDF is damaged and could not be opened.",
    },
    {
      code: "document-encrypted",
      es: "El PDF está protegido con contraseña.",
      en: "The PDF is password-protected.",
    },
    {
      code: "document-no-preview",
      es: "El PDF no tiene portada que mostrar.",
      en: "The PDF has no cover to show.",
    },
    {
      code: "component-missing",
      es: "Falta un componente de Mirk y no se pudo cargar.",
      en: "A Mirk component is missing and could not be loaded.",
    },
    {
      code: "store-locked",
      es: "Otra ventana de Mirk está usando los datos: hay que cerrarla y volver a intentar.",
      en: "Another Mirk window is using the data. Close it and try again.",
    },
    {
      code: "store-corrupt",
      es: "Los datos de Mirk no se pudieron leer.",
      en: "Mirk's data could not be read.",
    },
    {
      code: "store-newer",
      es: "Esta versión de Mirk es más vieja que sus datos: hay que actualizar Mirk.",
      en: "This Mirk is older than its data. Update Mirk.",
    },
    {
      code: "store-write",
      es: "No se pudo guardar: el cambio no se aplicó.",
      en: "It could not be saved. The change was not applied.",
    },
    {
      code: "provider-unreadable",
      es: "No se pudo leer la posición que guarda otro lector.",
      en: "A reading position saved by another reader could not be read.",
    },
    {
      code: "update-offline",
      es: "No hay conexión.",
      en: "There is no connection.",
    },
    {
      code: "update-refused",
      es: "GitHub no atendió el pedido: se reintenta al abrir.",
      en: "GitHub did not answer. Mirk retries on the next start.",
    },
    {
      code: "update-rejected",
      es: "La actualización no pasó la verificación y se descartó.",
      en: "The update failed verification and was discarded.",
    },
    {
      code: "update-write",
      es: "La actualización se descargó pero no se pudo instalar.",
      en: "The update downloaded but could not be installed.",
    },
    {
      code: "unknown",
      es: "Algo falló y Mirk no pudo identificar la causa.",
      en: "Something failed and Mirk could not name the cause.",
    },
  ] as const;

  it("holds the whole closed catalogue, with each sentence exactly as the spec writes it", () => {
    for (const { code, es, en } of table) {
      expect(catalogues.es[`error.${code}`], `es error.${code}`).toBe(es);
      expect(catalogues.en[`error.${code}`], `en error.${code}`).toBe(en);
    }
  });

  // The list is closed, so a code that is not in the table must not be in the catalogue either: a
  // private sixth sentence would be a phrase the spec never approved.
  it("adds no code the spec does not list", () => {
    const inCatalogue = Object.keys(catalogues.en)
      .filter((key) => key.startsWith("error."))
      .map((key) => key.slice("error.".length))
      .sort();
    expect(inCatalogue).toEqual(table.map((entry) => entry.code).sort());
  });

  // Two codes with the same words would mean the interface cannot tell the two causes apart, and the
  // reader would be told the wrong one — so each sentence is its own, in both languages.
  it("gives every code a sentence of its own", () => {
    for (const locale of ["en", "es"] as const) {
      const sentences = table.map((entry) => catalogues[locale][`error.${entry.code}`]);
      expect(new Set(sentences).size, locale).toBe(table.length);
    }
  });

  it("never leaves the Spanish as the English or the key itself", () => {
    for (const { code, es, en } of table) {
      expect(es, code).not.toBe(en);
      expect(es, code).not.toBe(`error.${code}`);
    }
  });
});
