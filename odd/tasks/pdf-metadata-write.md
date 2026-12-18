# pdf-metadata-write — opt-in write of title, author and cover into the PDF file

Feature for the document editor: when the user ticks a checkbox, the edited title, author and cover are written into the original PDF; originals and hashes are kept in SQLite so the change can be reverted.

## Specs

- S1 (opt-in, default off): "Por defecto, no se modifica el archivo, el usuario deberia activar el check en el formulario para que haga el cambio en el archivo original." — The editor has a checkbox "Write changes into the PDF file" that opens unchecked every time and resets to unchecked on open. Nothing writes to the PDF file unless the checkbox is checked at save time.
- S2 (write into the file): "una opcion que te permita modifcar el nombre, autor y portada del archivo como tal y no solo de como se representa en la aplicacion." — With the checkbox checked, saving writes into the PDF: `/Info /Title` = app title, `/Info /Author` = authors joined (", "), and the app cover choice into Mirk-owned Info keys (`MirkCoverPage` = zero-based page index, or `MirkCoverSource` = `image` + `MirkCoverImage` = `data:<mime>;base64,<bytes>`). When a value is cleared in the app (no title / no authors / default cover), the corresponding file value is removed. The app also updates its own facts (`documents.title`, `documents.author`) to the written values.
- S3 (cover travels with the file): "Algun tipo de metadata que pueda leer la aplicacion en caso de que el usuario quite el pdf y luego lo vuelva agregar" — On scan/import of a PDF carrying Mirk cover keys, the app applies them: `MirkCoverImage` is decoded and stored as the document cover image (`covers/{id}-cover.{ext}`, source = image); `MirkCoverPage` sets the cover page. `/Info /Title` and `/Info /Author` continue to populate the document facts as today.
- S4 (originals + revert): "Se debe guardar en un sqlite los datos originales de la obra, por si el usuario quiere revertir los cambios en cualquier momento." + "Metadatos originales + hash en SQLite" — On the first file edit of a document, SQLite stores its original file metadata (`title`, `author`, Mirk cover keys as found), the original file sha256 and the sha256 of the file after the write. Later file edits of the same document keep the first originals. The editor shows a "Revert file changes" action when originals exist: it verifies the current file sha256 equals the last written sha256, rewrites the file with the original metadata (removing Mirk keys if the original had none), restores `documents.title`/`documents.author` from the originals, and deletes the originals row.
- S5 (safety gates): a file that is encrypted, carries a digital signature (`/ByteRange`), or no longer matches the stored sha256 is refused with an error message; the file, the database and the editor state remain unchanged. Writes go through a sibling temporary file and a rename.

## Tasks

- T1 (S4, S5) mirk-store schema v15 `document_file_originals` + store methods. Route: writer. Commit: `feat(store): keep original PDF metadata and hashes for file edits`
- T2 (S2, S3, S5) mirk-scan `pdf_write` module: read/write `/Info`, Mirk cover keys, refusal gates, atomic replacement; lopdf promoted to a production dependency. Route: writer. Commit: `feat(scan): read and rewrite PDF metadata and Mirk cover keys`
- T3 (S2, S4, S5) mirk-app commands: `write_file_metadata`, `restore_file_metadata`; scan import applies Mirk cover keys. Route: writer. Commit: `feat(app): write and restore PDF file metadata`
- T4 (S1, S2, S4) UI checkbox in the document editor, revert button + confirm, i18n keys, README/docs update. Route: writer. Commit: `feat(ui): opt-in file metadata write in the document editor`

## Log

- L1 (original request, verbatim): "Hay que realizar una feature para agregar en el formulario de edicion de obra. La feature que tengo pensada es una opcion que te permita modifcar el nombre, autor y portada del archivo como tal y no solo de como se representa en la aplicacion. Por defecto, no se modifica el archivo, el usuario deberia activar el check en el formulario para que haga el cambio en el archivo original. Se debe guardar en un sqlite los datos originales de la obra, por si el usuario quiere revertir los cambios en cualquier momento. Investiga, analiza y propon la implementacion"
- L2 (user decision, cover semantics, verbatim): "Algun tipo de metadata que pueda leer la aplicacion en caso de que el usuario quite el pdf y luego lo vuelva agregar"
- L3 (user decision, revert storage, verbatim): "Metadatos originales + hash en SQLite"
- L4 (user approval, verbatim): "dale" — approves the proposal in the previous assistant turn: Mirk metadata block in the PDF read back on re-import, SQLite v15 originals table, safety gates, app-side commands and editor UI.
