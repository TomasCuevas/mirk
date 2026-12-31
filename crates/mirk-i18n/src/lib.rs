//! The one string catalogue for the interface.
//!
//! Every word a person reads lives here, keyed, so no literal is scattered through a view and a second
//! language is a table rather than a rewrite. English is the default; Spanish is the first real
//! alternative. The catalogues are generated from the Svelte-era `web/src/lib/i18n.ts` (`catalog.rs`; the
//! TypeScript source was removed with the web stack) and pinned
//! key-for-key by the tests in this crate.
//!
//! Interpolation is deliberately tiny — `{name}` placeholders only. A full i18n runtime (plurals,
//! gender, ICU) is a later task; this is the smallest thing the interface needs.

pub mod catalog;

/// A language the interface has words for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Locale {
    En,
    Es,
}

/// The languages this build ships with. A check written against it cannot drift from [`Locale`].
pub const LOCALES: [Locale; 2] = [Locale::En, Locale::Es];

impl Locale {
    /// The language's tag, the value the store records and the tray speaks.
    pub const fn as_str(self) -> &'static str {
        match self {
            Locale::En => "en",
            Locale::Es => "es",
        }
    }

    /// Whether `value` names a language this build knows.
    ///
    /// It takes anything on purpose: the value arrives from outside the interface — the stored setting,
    /// which the desktop process also writes — so it has to be checked before a view uses it. An
    /// unknown locale would render keys with no words behind them and leave the tray with no labels,
    /// which is why "unknown" and "stored" are different answers.
    pub fn parse(value: &str) -> Option<Locale> {
        match value {
            "en" => Some(Locale::En),
            "es" => Some(Locale::Es),
            _ => None,
        }
    }

    /// A translator for this language.
    pub const fn translate(self) -> Translate {
        Translate { locale: self }
    }
}

/// A template: the raw sentence with its `{placeholders}` still in it.
fn template(locale: Locale, key: &str) -> Option<&'static str> {
    match locale {
        Locale::En => catalog::en(key),
        Locale::Es => catalog::es(key),
    }
}

/// The last resort for a key nobody named: the English template, or nothing at all.
fn english(key: &str) -> Option<&'static str> {
    catalog::en(key)
}

/// Looks a key up and interpolates its parameters. Missing keys come back as the key itself.
#[derive(Clone, Copy)]
pub struct Translate {
    locale: Locale,
}

impl Translate {
    /// The sentence `key` names, with no parameters substituted.
    pub fn get(&self, key: &str) -> String {
        self.with(key, &[])
    }

    /// The sentence `key` names, with `{name}` placeholders substituted from `params`.
    ///
    /// A placeholder with no matching parameter stays as it was written — the same rule the interface
    /// has always had: a missing parameter is visible, not silently blanked.
    pub fn with(&self, key: &str, params: &[(&str, &str)]) -> String {
        let raw = template(self.locale, key)
            .or_else(|| english(key))
            .unwrap_or(key);
        interpolate(raw, params)
    }

    /// The language this translator speaks.
    pub const fn locale(&self) -> Locale {
        self.locale
    }

    /// The sentence the catalogue holds for `code`, or the generic phrase.
    ///
    /// A missing, empty or unlisted code says `error.unknown` instead of showing the code or the raw
    /// text: a person cannot act on `folder-imaginary`, and an English errno in the middle of a Spanish
    /// sentence is exactly what this translation removes.
    ///
    /// "Listed" is asked of the shipping catalogue, never of a translator's output: a translator is
    /// allowed to return the key, and inferring "unmapped" from that identity would turn every code into
    /// the generic phrase wherever a translator is not the real one. Both catalogues hold the same keys,
    /// so English is enough to decide membership.
    pub fn error_sentence(&self, code: Option<&str>) -> String {
        let fallback = format!("error.{}", UNKNOWN_ERROR_CODE);
        match code {
            None | Some("") => self.get(&fallback),
            Some(code) => {
                let key = format!("error.{code}");
                if is_listed(&key) {
                    self.get(&key)
                } else {
                    self.get(&fallback)
                }
            }
        }
    }
}

/// The catalogue's code for a failure nobody named.
///
/// It is `unknown` rather than a sentence because the code is what travels: the backend may use it too,
/// and the closed list names this one as the fallback.
pub const UNKNOWN_ERROR_CODE: &str = "unknown";

/// Whether the shipping catalogue holds `key`.
pub fn is_listed(key: &str) -> bool {
    catalog::KEYS.contains(&key)
}

fn interpolate(template: &str, params: &[(&str, &str)]) -> String {
    if params.is_empty() {
        return template.to_string();
    }
    let mut out = String::with_capacity(template.len());
    let bytes = template.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'{' {
            if let Some(close) = template[index + 1..].find('}') {
                let name = &template[index + 1..index + 1 + close];
                if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                    let value = params
                        .iter()
                        .find(|(key, _)| *key == name)
                        .map(|(_, value)| *value);
                    match value {
                        Some(value) => out.push_str(value),
                        None => out.push_str(&template[index..index + close + 2]),
                    }
                    index += close + 2;
                    continue;
                }
            }
        }
        let ch = template[index..]
            .chars()
            .next()
            .expect("index is a char boundary");
        out.push(ch);
        index += ch.len_utf8();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys() -> &'static [&'static str] {
        catalog::KEYS
    }

    #[test]
    fn both_catalogues_hold_the_same_keys_and_no_empty_word() {
        for key in keys() {
            let en = catalog::en(key).unwrap_or_else(|| panic!("english misses {key}"));
            let es = catalog::es(key).unwrap_or_else(|| panic!("spanish misses {key}"));
            assert!(!en.trim().is_empty(), "empty english for {key}");
            assert!(!es.trim().is_empty(), "empty spanish for {key}");
        }
        assert_eq!(keys().len(), 455, "the catalogue key count");
    }

    #[test]
    fn every_placeholder_exists_in_both_languages() {
        fn placeholders(value: &str) -> Vec<String> {
            let mut found = Vec::new();
            let mut rest = value;
            while let Some(open) = rest.find('{') {
                let after = &rest[open + 1..];
                let Some(close) = after.find('}') else { break };
                found.push(after[..close].to_string());
                rest = &after[close + 1..];
            }
            found.sort();
            found
        }
        for key in keys() {
            let en = placeholders(catalog::en(key).unwrap());
            let es = placeholders(catalog::es(key).unwrap());
            assert_eq!(en, es, "placeholders differ for {key}");
        }
    }

    #[test]
    fn a_locale_is_only_what_this_build_ships() {
        assert_eq!(Locale::parse("en"), Some(Locale::En));
        assert_eq!(Locale::parse("es"), Some(Locale::Es));
        assert_eq!(Locale::parse(""), None);
        assert_eq!(Locale::parse("fr"), None);
        assert_eq!(Locale::parse("EN"), None);
    }

    #[test]
    fn a_key_with_no_words_comes_back_as_itself() {
        assert_eq!(Locale::En.translate().get("no.such.key"), "no.such.key");
        assert_eq!(Locale::Es.translate().get("no.such.key"), "no.such.key");
    }

    #[test]
    fn placeholders_are_substituted_and_unknown_ones_stay() {
        let t = Locale::Es.translate();
        let sentence = t.with("settings.folders.removalMany", &[("count", "3")]);
        assert!(sentence.contains('3'), "{sentence}");
        assert!(!sentence.contains("{count}"), "{sentence}");

        let partial = t.with("settings.folders.covered", &[]);
        assert!(partial.contains("{folder}"), "{partial}");
    }

    #[test]
    fn the_history_options_copy_ships_in_both_languages() {
        for key in [
            "history.menu.aria",
            "history.menu.backups",
            "history.menu.clear",
            "history.pagesShow",
            "history.pagesHide",
            "history.pagesRead",
            "history.pageRead",
            "history.pagesRangesAria",
            "history.pageRangesAria",
            "history.pagesRangeAria",
            "history.pagesAnd",
            "history.eyebrow.copies",
            "history.backups.title",
            "history.backups.emptyTitle",
            "history.clear.title",
            "history.clear.body",
            "history.clear.callout",
            "history.restore.title",
            "history.restore.body",
            "history.restore.callout",
            "history.delete.title",
            "history.delete.body",
            "history.delete.callout",
            "history.notice.cleared",
            "history.notice.restored",
            "history.notice.restoredSkippedMany",
            "history.notice.deleted",
            "history.error.clear",
            "history.error.restore",
            "history.error.delete",
            "history.error.backups",
            "history.error.store",
        ] {
            assert!(is_listed(key), "the catalogue misses {key}");
            let en = Locale::En.translate().get(key);
            let es = Locale::Es.translate().get(key);
            assert_ne!(en, key);
            assert_ne!(es, key);
            assert_ne!(en, es, "{key} should be translated in both languages");
        }
    }

    #[test]
    fn the_history_pages_copy_matches_the_approved_wording() {
        let es = Locale::Es.translate();
        let en = Locale::En.translate();
        assert_eq!(es.get("history.pagesShow"), "Ver páginas");
        assert_eq!(es.get("history.pagesHide"), "Ocultar páginas");
        assert_eq!(
            es.with("history.pagesRead", &[("count", "16")]),
            "Páginas leídas · 16"
        );
        assert_eq!(
            es.with("history.pageRead", &[("count", "1")]),
            "Página leída · 1"
        );
        assert_eq!(
            es.with("history.pagesRangeAria", &[("from", "12"), ("to", "21")]),
            "12 a 21"
        );
        assert_eq!(es.get("history.pagesAnd"), "y");
        assert_eq!(
            es.with("history.pagesRangesAria", &[("ranges", "12 a 21")]),
            "Páginas 12 a 21"
        );
        assert_eq!(
            es.with("history.pageRangesAria", &[("ranges", "5")]),
            "Página 5"
        );
        assert_eq!(en.get("history.pagesShow"), "Show pages");
        assert_eq!(en.get("history.pagesHide"), "Hide pages");
        assert_eq!(
            en.with("history.pagesRead", &[("count", "16")]),
            "Pages read · 16"
        );
        assert_eq!(
            en.with("history.pagesRangeAria", &[("from", "12"), ("to", "21")]),
            "12 to 21"
        );
        assert_eq!(en.get("history.pagesAnd"), "and");
    }

    #[test]
    fn the_whats_new_copy_ships_in_both_languages() {
        let keys = [
            "whatsNew.kicker",
            "whatsNew.title",
            "whatsNew.subtitle.multi",
            "whatsNew.subtitle.single",
            "whatsNew.subtitle.all",
            "whatsNew.close",
            "whatsNew.escHint",
            "whatsNew.done",
            "whatsNew.currentVersion",
            "whatsNew.listLabel",
            "whatsNew.versionLabel",
            "whatsNew.v0_7_0.date",
            "whatsNew.v0_6_1.date",
            "whatsNew.v0_6_0.date",
            "whatsNew.v0_5_0.date",
            "whatsNew.v0_4_0.date",
            "whatsNew.v0_3_0.date",
            "whatsNew.v0_1_0.date",
        ];
        for key in keys {
            assert!(is_listed(key), "the catalogue misses {key}");
            let en = Locale::En.translate().get(key);
            let es = Locale::Es.translate().get(key);
            assert_ne!(en, key);
            assert_ne!(es, key);
            assert_ne!(en, es, "{key} should be translated in both languages");
        }
    }

    #[test]
    fn the_whats_new_copy_matches_the_approved_wording() {
        let es = Locale::Es.translate();
        let en = Locale::En.translate();
        assert_eq!(es.get("whatsNew.kicker"), "Novedades");
        assert_eq!(es.get("whatsNew.title"), "Novedades de Mirk");
        assert_eq!(
            es.with(
                "whatsNew.subtitle.multi",
                &[("current", "0.7.0"), ("previous", "0.4.0"), ("count", "4")]
            ),
            "Estás en la 0.7.0. Estos son todos los cambios desde la 0.4.0 — 4 versiones nuevas."
        );
        assert_eq!(
            es.with("whatsNew.subtitle.single", &[("current", "0.7.0")]),
            "Estás en la 0.7.0. Estos son los cambios de esta versión."
        );
        assert_eq!(
            es.with("whatsNew.subtitle.all", &[("current", "0.7.0")]),
            "Estos son todos los cambios que incorporó Mirk hasta la 0.7.0."
        );
        assert_eq!(es.get("whatsNew.close"), "Cerrar");
        assert_eq!(es.get("whatsNew.escHint"), "Podés cerrar con Esc");
        assert_eq!(es.get("whatsNew.done"), "Entendido");
        assert_eq!(es.get("whatsNew.currentVersion"), "Versión actual");
        assert_eq!(es.get("whatsNew.listLabel"), "Cambios de las versiones");
        assert_eq!(
            es.with("whatsNew.versionLabel", &[("version", "0.7.0")]),
            "Versión 0.7.0"
        );
        assert_eq!(en.get("whatsNew.kicker"), "What's new");
        assert_eq!(en.get("whatsNew.title"), "What's new in Mirk");
        assert_eq!(en.get("whatsNew.done"), "Got it");
        assert_eq!(en.get("whatsNew.escHint"), "Press Esc to close");
        assert_eq!(es.get("whatsNew.v0_7_0.date"), "29 dic 2026");
        assert_eq!(en.get("whatsNew.v0_7_0.date"), "Dec 29, 2026");
        assert_eq!(es.get("whatsNew.v0_6_1.date"), "27 dic 2026");
        assert_eq!(es.get("whatsNew.v0_6_0.date"), "25 dic 2026");
        assert_eq!(es.get("whatsNew.v0_5_0.date"), "24 dic 2026");
        assert_eq!(es.get("whatsNew.v0_4_0.date"), "18 dic 2026");
        assert_eq!(es.get("whatsNew.v0_3_0.date"), "16 dic 2026");
        assert_eq!(es.get("whatsNew.v0_1_0.date"), "3 nov 2026");
        assert_eq!(en.get("whatsNew.v0_1_0.date"), "Nov 3, 2026");
        assert_eq!(
            es.get("whatsNew.v0_8_0.c1"),
            "Después de una actualización, Mirk te muestra una ventana con todo lo que cambió desde la versión que tenías, aunque hayas salteado varias versiones."
        );
        assert_eq!(
            es.get("whatsNew.v0_8_0.c2"),
            "Las novedades están explicadas con palabras simples y agrupadas por versión, para que sepas qué cambió sin entrar en detalles técnicos."
        );
        assert_eq!(
            es.get("whatsNew.v0_7_0.c1"),
            "Las páginas leídas ahora cuentan solo si permaneciste en ellas el tiempo suficiente. Las hojeadas rápidas ya no suman páginas ni tiempo."
        );
        assert_eq!(
            es.get("whatsNew.v0_6_1.c1"),
            "Mientras leés, F11 (o Fn+F11) activa el modo concentración: se ocultan los controles y la ventana pasa a pantalla completa. Otra vez F11 o Esc para volver."
        );
        assert_eq!(
            es.get("whatsNew.v0_5_0.c1"),
            "Desde el editor podés guardar el título, los autores y la portada directamente en el archivo PDF. Mirk conserva el original para que puedas volver atrás."
        );
        let whats_new_keys: Vec<_> = keys()
            .iter()
            .filter(|key| key.starts_with("whatsNew."))
            .collect();
        assert_eq!(whats_new_keys.len(), 57, "whatsNew key count");
    }

    #[test]
    fn the_library_loading_more_copy_ships_in_both_languages() {
        assert!(is_listed("library.loadingMore"));
        assert_eq!(
            Locale::Es.translate().get("library.loadingMore"),
            "Cargando más libros…"
        );
        assert_eq!(
            Locale::En.translate().get("library.loadingMore"),
            "Loading more books…"
        );
    }

    #[test]
    fn the_update_chip_installed_version_copy_matches_the_approved_wording() {
        let en = Locale::En.translate();
        let es = Locale::Es.translate();
        assert_eq!(
            en.with("update.chip.installed", &[("version", "v0.8.1")]),
            "Installed version v0.8.1"
        );
        assert_eq!(
            es.with("update.chip.installed", &[("version", "v0.8.1")]),
            "Versión instalada v0.8.1"
        );
    }

    #[test]
    fn the_two_languages_say_different_words() {
        let en = Locale::En.translate();
        let es = Locale::Es.translate();
        assert_eq!(en.get("nav.settings"), "Settings");
        assert_eq!(es.get("nav.settings"), "Ajustes");
        assert_ne!(en.get("app.outsideTauri"), es.get("app.outsideTauri"));
    }

    #[test]
    fn an_unlisted_empty_or_missing_error_code_says_the_generic_phrase() {
        let t = Locale::Es.translate();
        let generic = t.get("error.unknown");
        assert_eq!(
            t.error_sentence(Some("store-locked")),
            t.get("error.store-locked")
        );
        assert_eq!(t.error_sentence(Some("folder-imaginary")), generic);
        assert_eq!(t.error_sentence(Some("")), generic);
        assert_eq!(t.error_sentence(None), generic);
    }
}
