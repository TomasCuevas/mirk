# Mirk speaks its own error phrases

## Context

The application already shows "No se pudo cargar la biblioteca: {message}", "El escaneo falló: {message}" and "No se pudo comprobar si hay una versión nueva: {reason}". The placeholder is the raw text the backend produced: `i/o error: permission denied (os error 13)`, `provider \`evince\` failed: unexpected end of file`, `storage error: database is locked`. That is honest and unreadable at the same time: the person reads English, sees an errno they cannot act on, and the sentence asks them to do something it never names.

The owner's decision, verbatim: **"Mirk debe traducirlo a frases propias. Traduce unos 20 si es que hay, no te quedes solo con cinco o seis"**.

## Specs

- **S1** — Mirk translates the cause into its own sentence. The raw text is not shown in the interface: it goes to stderr, where this project already reports what the interface declines to show.
- **S2** — The mapping is by **cause, never by parsing text**. Rust labels the failure with a stable `reason_code` next to the human `reason`; the frontend translates the code. Matching English substrings of `io::Error` inside the UI would break the day a dependency rewords its message.
- **S3** — The catalogue below is closed: twenty codes. A failure that matches none of them is not silent — it says the generic phrase and keeps the raw text in the log.
- **S4** — **Decided by the owner: neutral impersonal.** The catalogue already speaks this way in 445 of its 448 Spanish strings — it names the thing, not the reader ("La biblioteca está vacía", "Un documento aparece en estas listas cuando una fuente registra por dónde va"), and only three strings carry an explicit imperative. Voseo and usted were both considered and rejected: voseo would force a rewrite of 448 strings, usted would force a person onto 445 impersonal ones. The three voseo strings the design pass had introduced in the mockups were corrected.
- **S5** — No new envelope strings: `scan.failure`, `library.error`, `settings.update.failed`, `reader.failed` keep their shape. Only `{reason}` changes its source, from raw text to translated code.

## The catalogue

### Carpetas y archivos

| Code | Spanish | English | Source |
|---|---|---|---|
| `folder-permission` | Mirk no tiene permiso para leer esa carpeta. | Mirk does not have permission to read that folder. | `io::ErrorKind::PermissionDenied` while scanning |
| `folder-missing` | Esa carpeta ya no está en su ruta. | That folder is no longer at its path. | `ErrorKind::NotFound` on a watched folder |
| `folder-covered` | Ya la cubre otra carpeta vigilada: no hace falta agregarla. | Another watched folder already covers it. | `MirkError::*` "…already covered by the watched folder…" |
| `folder-contains-covered` | Adentro hay una carpeta que ya se vigila: hay que quitarla primero. | It contains a folder that is already watched. Remove that one first. | the reverse nesting check |
| `folder-not-a-directory` | Eso es un archivo, no una carpeta. | That is a file, not a folder. | path resolves to a file |
| `folder-unreadable` | No se pudo leer el contenido de la carpeta. | The folder's contents could not be read. | "cannot read the directory" / "a directory entry" / "the entry's type" |
| `disk-full` | No queda espacio en el disco. | The disk is full. | `ErrorKind::StorageFull` |
| `disk-read-only` | El disco está en sólo lectura. | The disk is read-only. | `ErrorKind::ReadOnlyFilesystem` |

### Documentos

| Code | Spanish | English | Source |
|---|---|---|---|
| `document-missing` | El archivo ya no está en esa carpeta. | The file is no longer in that folder. | `ErrorKind::NotFound` when opening |
| `document-permission` | No tiene permiso para abrir el archivo. | You don't have permission to open the file. | `PermissionDenied` when opening |
| `document-corrupt` | El PDF está dañado y no se pudo abrir. | The PDF is damaged and could not be opened. | pdfium open failure |
| `document-encrypted` | El PDF está protegido con contraseña. | The PDF is password-protected. | pdfium/`CoverOutcome::Unavailable` encrypted |
| `document-no-preview` | El PDF no tiene portada que mostrar. | The PDF has no cover to show. | `CoverOutcome::Unavailable` |
| `component-missing` | Falta un componente de Mirk y no se pudo cargar. | A Mirk component is missing and could not be loaded. | "`{component}` could not be loaded" |

### Datos guardados

| Code | Spanish | English | Source |
|---|---|---|---|
| `store-locked` | Otra ventana de Mirk está usando los datos: hay que cerrarla y volver a intentar. | Another Mirk window is using the data. Close it and try again. | `storage error: database is locked` |
| `store-corrupt` | Los datos de Mirk no se pudieron leer. | Mirk's data could not be read. | `storage error: …` unreadable file |
| `store-newer` | Esta versión de Mirk es más vieja que sus datos: hay que actualizar Mirk. | This Mirk is older than its data. Update Mirk. | schema version newer than the build |
| `store-write` | No se pudo guardar: el cambio no se aplicó. | It could not be saved. The change was not applied. | "cannot persist the document" / store write |

### Proveedores y actualización

| Code | Spanish | English | Source |
|---|---|---|---|
| `provider-unreadable` | No se pudo leer la posición que guarda otro lector. | A reading position saved by another reader could not be read. | "provider `{provider}` failed" / `Adapter` |
| `update-offline` | No hay conexión. | There is no connection. | update check without network |
| `update-refused` | GitHub no atendió el pedido: se reintenta al abrir. | GitHub did not answer. Mirk retries on the next start. | HTTP status / rate limit |
| `update-rejected` | La actualización no pasó la verificación y se descartó. | The update failed verification and was discarded. | signature check |
| `update-write` | La actualización se descargó pero no se pudo instalar. | The update downloaded but could not be installed. | permission/write failure |

**Fallback:** `unknown` — "Algo falló y Mirk no pudo identificar la causa." / "Something failed and Mirk could not name the cause." The raw text stays in stderr and, when the person asks for details, in the log path the application already prints.

## Consequences for the mockups

`design/v2-screens/14-estados.html` drew two failures with invented raw text. They now use the catalogue: the scan error says its code's sentence, the update failure says `update-offline`. Nothing else in the bench changes: the dialog, the tones and the layouts were already right — what was missing was the words.

## Note on the dismissed update version

"Once per version" needs one remembered value. `settings` is already a `key VALUE` table
(`crates/mirk-store/src/lib.rs`), so the dismissed version is a **key, not a schema change** — no
migration, no bump. The earlier assumption that it touched the schema was wrong.

## Implementation order

1. Rust: add `reason_code` to `ScanFailure` and map `MirkError`/`io::ErrorKind` to the twenty codes at the place the cause is known.
2. Frontend: translate by code; keep `{reason}` → text from the code, raw text to console.
3. `i18n.ts`: twenty new keys per language, `error.<code>`.
