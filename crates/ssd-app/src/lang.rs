//! The language of a run's text (`ssd_menus::Language`): the PC file's choice (the Accessibility page's Language
//! row, or the first launch's picker), unless `--lang` names one for the run. Only the Enhanced mode draws a
//! translation; Classic is the original's English whatever the choice.
//!
//! A translation is the player's files, read at run time (nothing of it is built in), named by the language's code:
//! `<code>.tsv`, the game's text (`ssd_catalogue::translation`), and `ui-<code>.tsv`, the HD menus' words
//! (`ssd_menus::ui_text`, optional), in the data folder (`SSD_DATA_DIR`, the app's folder on Android), else next to
//! the executable, and a font in a `fonts` folder there. Every `<code>.tsv` there that is a translation is a language
//! the player is offered (`zh-hk.tsv` is Traditional Chinese for Hong Kong, as it always was), named by the file's
//! `#name` line and drawn with the font its `#font` line names first ([`ssd_catalogue::translation::Header`]).
//! Without a translation, or for a key it lacks, the text stays English; a missing file is said once in the log.
//! The rows that key a chapter's message (`msg:<chapter>:<id>`) are read with the session of the run
//! ([`configure_session`]): the chapter's own, over the plain keys; none in the main story.

use crate::paths;
use ssd_catalogue::translation::{Header, Translation};
use ssd_hd::translate::{ChineseFace, Overlay};
use ssd_menus::Language;
use ssd_menus::language::Locale;
use ssd_menus::options::Values;
use ssd_menus::ui_text::UiText;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// The language `--lang` gave, which wins over the PC file for the run.
static OVERRIDE: Mutex<Option<Language>> = Mutex::new(None);
/// The translations, each read on the first use of its language (`None` inside: looked for and not found, or
/// unreadable), and forgotten by [`configure`]: Android runs the game more than once in a process.
static TABLE: Mutex<Vec<(Language, Option<Arc<Translation>>)>> = Mutex::new(Vec::new());
/// The session of the run, which a translation's `msg:` rows are read for ([`configure_session`]).
static SESSION: Mutex<Session> = Mutex::new(Session { chapter: None, messages: Vec::new() });
/// The HD menus' words of each language, read and forgotten as [`TABLE`] is.
static UI_TABLE: Mutex<Vec<(Language, Option<Arc<UiText>>)>> = Mutex::new(Vec::new());
/// A font file's bytes, shared.
type FontData = Arc<[u8]>;
/// The font of the HD menus for each language (see [`cjk_font`]), read on first use and kept.
static FONT: Mutex<Vec<(Language, Option<FontData>)>> = Mutex::new(Vec::new());
/// The fonts made for the translations' text, by font file, on first use.
static FACES: Mutex<Vec<(Font, Option<Arc<ChineseFace>>)>> = Mutex::new(Vec::new());

/// A session, as a translation reads it.
struct Session {
    /// The chapter; `None`, the main story.
    chapter: Option<String>,
    /// Each message of the data packs by id, with the table and the index of its string
    /// (`ssd_mod::Image::message_strings`).
    messages: Vec<(u16, u8, u16)>,
}

/// The value of `key` in `slot`, read with `read` on the first use of `key`.
fn looked_up_for<K: PartialEq, T: Clone>(
    slot: &Mutex<Vec<(K, Option<T>)>>,
    key: K,
    read: impl FnOnce() -> Option<T>,
) -> Option<T> {
    let mut slot = slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((_, value)) = slot.iter().find(|(read_for, _)| *read_for == key) {
        return value.clone();
    }
    let value = read();
    slot.push((key, value.clone()));
    value
}

/// Sets the language of the command line (`None`: the PC file's), forgets the files read by an earlier run, and
/// offers in the Options' Language row (and the first launch's choice) the translations the player has
/// ([`offered`]).
pub fn configure(language: Option<Language>) {
    ssd_menus::options::offer_languages(offered());
    *OVERRIDE.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = language;
    TABLE.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
    UI_TABLE.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
    *CHOSEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
}

/// Sets the session of the run, which the translations are read for: its chapter (`None`: the main story) and the
/// messages of its data packs, by id with the table and the index of each one's string
/// (`ssd_mod::Image::message_strings`). A translation read for another session is forgotten.
pub fn configure_session(chapter: Option<String>, messages: Vec<(u16, u8, u16)>) {
    *SESSION.lock().unwrap_or_else(std::sync::PoisonError::into_inner) =
        Session { chapter, messages };
    TABLE.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
}

/// `table` as the session of the run reads it: the `msg:` rows of its chapter over the plain keys of their strings,
/// the others left out ([`Translation::in_session`]).
fn in_session(table: Translation) -> Translation {
    let session = SESSION.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    table.in_session(session.chapter.as_deref(), |id| {
        session
            .messages
            .iter()
            .find(|&&(message, ..)| message == id)
            .map(|&(_, table, index)| (table, index))
    })
}

/// The language the command line gave, if it gave one.
pub fn overridden() -> Option<Language> {
    *OVERRIDE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The language of a run whose PC file holds `values`: the command line's, else the file's, else English.
pub fn effective(values: &Values) -> Language {
    overridden().or_else(|| Language::from_values(values)).unwrap_or_default()
}

/// The folders the player's files of the translation are looked for in, in order: the data folder, then the
/// executable's.
fn places() -> Vec<PathBuf> {
    let mut places = vec![paths::data_dir()];
    if let Some(dir) = std::env::current_exe().ok().and_then(|exe| exe.parent().map(PathBuf::from))
    {
        places.push(dir);
    }
    places
}

/// The first of `places` that holds the file `name`.
fn find_in(places: &[PathBuf], name: &str) -> Option<PathBuf> {
    places.iter().map(|dir| dir.join(name)).find(|path| path.is_file())
}

/// The file of the game's text in `language`: `<code>.tsv`; `None` for English.
#[must_use]
pub fn table_file(language: Language) -> Option<String> {
    (!language.is_english()).then(|| format!("{}.tsv", language.code()))
}

/// The file of the HD menus' words in `language`: `ui-<code>.tsv`; `None` for English.
#[must_use]
pub fn ui_file(language: Language) -> Option<String> {
    (!language.is_english()).then(|| format!("ui-{}.tsv", language.code()))
}

/// A translation found in a folder: its language with the name it shows, and the font its file names first.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Found {
    locale: Locale,
    font: Option<String>,
}

/// The translations in `places`, sorted by code: each `<code>.tsv` whose name is a language's code (lower case, as
/// `--lang` writes it) and whose text is a translation (its columns after its header), the first place's file for a
/// code. `en.tsv` (English is built in) and the menus' `ui-*.tsv` are not languages. A translation under another name
/// is not one either, and the log says which name it should have ([`suggested_name`]).
fn found_in(places: &[PathBuf]) -> Vec<Found> {
    let mut found: Vec<Found> = Vec::new();
    for dir in places {
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        paths.sort();
        for path in paths {
            let Some(file) = path.file_name().and_then(|name| name.to_str()) else { continue };
            let Some(code) = file.strip_suffix(".tsv") else { continue };
            let Some(language) =
                Language::from_code(code).filter(|language| language.code() == code)
            else {
                if let Some(name) = suggested_name(file)
                    && let Ok(Some(_)) = Header::read(&path)
                {
                    log::info!("{file} is not a language file name: rename it {name}");
                }
                continue;
            };
            if language.is_english() || found.iter().any(|known| known.locale.language == language)
            {
                continue;
            }
            match Header::read(&path) {
                Ok(Some(header)) => found.push(Found {
                    locale: Locale {
                        language,
                        name: header.name.unwrap_or_else(|| language.default_name()),
                    },
                    font: header.font,
                }),
                Ok(None) => {
                    log::info!("{}: not a translation (no key and zh columns)", path.display());
                }
                Err(error) => log::warn!("{}: {error}", path.display()),
            }
        }
    }
    found.sort_by_key(|known| known.locale.language);
    found
}

/// The name a `.tsv` should have when its own name is not a language's code as `--lang` writes it (lower case letters,
/// digits and `-`): `zh_TW.tsv` should be `zh-tw.tsv`. `None` for a name that is one already, for English (built in),
/// for the menus' `ui-*` files, and for a name no code can be made of.
fn suggested_name(file: &str) -> Option<String> {
    let stem = file.strip_suffix(".tsv")?;
    let language = Language::from_code(&code_of(stem))?;
    (!language.is_english() && language.code() != stem).then(|| format!("{}.tsv", language.code()))
}

/// `stem` made into a code: lower case, each run of other characters (`_`, `.`, a space) one `-`, no `-` at either end.
fn code_of(stem: &str) -> String {
    let mut code = String::new();
    for c in stem.chars().map(|c| c.to_ascii_lowercase()) {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            code.push(c);
        } else if !code.ends_with('-') {
            code.push('-');
        }
    }
    code.trim_matches('-').to_owned()
}

/// The translations of `places`: all of them, the one without a font to draw it ([`font_for`]) under a name that says
/// which font is missing (its text stays English).
fn offered_in(places: &[PathBuf]) -> Vec<Locale> {
    found_in(places)
        .into_iter()
        .map(|known| {
            let mut locale = known.locale;
            if font_for(places, known.font.as_deref()).is_none() {
                let wanted = known.font.as_deref().filter(|name| !name.is_empty());
                // A name in another script may be the very thing that cannot be drawn.
                let name = if locale.name.is_ascii() {
                    locale.name.as_str()
                } else {
                    locale.language.code()
                };
                locale.name = format!("{name}: missing font {}", wanted.unwrap_or("NotoSansHK"));
            }
            locale
        })
        .collect()
}

/// The translations the player has, sorted by code (see [`offered_in`]). With none the language is never asked and
/// the Options have no Language row, so the game is as it is without this feature.
pub fn offered() -> Vec<Locale> {
    offered_in(&places())
}

/// The translation of `language`, read on first use; `None` for English, and when the file is missing or cannot be
/// read (said once in the log: the text stays English).
pub fn translation(language: Language) -> Option<Arc<Translation>> {
    let file = table_file(language)?;
    looked_up_for(&TABLE, language, || {
        let places = places();
        let Some(path) = find_in(&places, &file) else {
            let looked: Vec<String> = places.iter().map(|dir| dir.display().to_string()).collect();
            log::warn!("no {file} in {}: the text stays English", looked.join(" or "));
            return None;
        };
        match Translation::read(&path).map(in_session) {
            Ok(table) => {
                log::info!("translation: {} texts from {}", table.len(), path.display());
                Some(Arc::new(table))
            }
            Err(error) => {
                log::warn!("{}: {error}; the text stays English", path.display());
                None
            }
        }
    })
}

/// The HD menus' words in `language`, read on first use; `None` for English, and when the file is missing or cannot
/// be read (said once in the log: the menus stay English).
pub fn ui_text(language: Language) -> Option<Arc<UiText>> {
    let file = ui_file(language)?;
    looked_up_for(&UI_TABLE, language, || read_ui_text(&places(), &file))
}

/// The menus' table of the first of `places` that holds the file `file` ([`ui_file`]).
fn read_ui_text(places: &[PathBuf], file: &str) -> Option<Arc<UiText>> {
    let Some(path) = find_in(places, file) else {
        log::warn!("no {file} beside the translation: the HD menus stay English");
        return None;
    };
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            let table = UiText::parse(&text);
            log::info!("menus: {} rows from {}", table.len(), path.display());
            Some(Arc::new(table))
        }
        Err(error) => {
            log::warn!("{}: {error}; the HD menus stay English", path.display());
            None
        }
    }
}

/// The rank of a font file of the `fonts` folder of a place (the lowest is taken): a file whose name starts with
/// `first` (a translation's `#font`, any case), then Noto Sans HK (SIL OFL), then Noto Sans TC, the regular weight
/// first in each. Fonts of the player's, never built in.
fn font_rank(name: &str, first: Option<&str>) -> Option<u8> {
    let extension = std::path::Path::new(name).extension()?;
    if !(extension.eq_ignore_ascii_case("ttf") || extension.eq_ignore_ascii_case("otf")) {
        return None;
    }
    let lower = name.to_ascii_lowercase();
    let first = first.map(str::to_ascii_lowercase).filter(|first| !first.is_empty());
    let family = if first.is_some_and(|first| lower.starts_with(&first)) {
        0
    } else if lower.starts_with("notosanshk") {
        2
    } else if lower.starts_with("notosanstc") {
        4
    } else {
        return None;
    };
    Some(family + u8::from(!lower.contains("-regular")))
}

/// The best font file of the `fonts` folders of `places` for a translation whose file names `first` (see
/// [`font_rank`]).
fn find_font(places: &[PathBuf], first: Option<&str>) -> Option<PathBuf> {
    places
        .iter()
        .filter_map(|dir| std::fs::read_dir(dir.join("fonts")).ok())
        .flat_map(|entries| entries.flatten().map(|entry| entry.path()))
        .filter_map(|path| {
            let rank = font_rank(path.file_name()?.to_str()?, first)?;
            Some((rank, path))
        })
        .min_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)))
        .map(|(_, path)| path)
}

/// A font of a translation: a file of the player's, or one built into the game.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Font {
    File(PathBuf),
    BuiltIn(&'static str, &'static [u8]),
}

/// The font built into the game whose name starts with `name` (any case), for a translation that names it.
fn built_in(name: &str) -> Option<Font> {
    let fonts: [(&str, &[u8]); 4] = [
        ("dotgothic16", crate::theme::DOT_GOTHIC_16),
        ("sharetechmono", ssd_hd::font::SHARE_TECH_MONO),
        ("ibmplexsans", crate::theme::IBM_PLEX_SANS),
        ("jetbrainsmono", crate::theme::JETBRAINS_MONO),
    ];
    let name = name.to_ascii_lowercase();
    fonts
        .into_iter()
        .find(|(family, _)| name.starts_with(family))
        .map(|(family, bytes)| Font::BuiltIn(family, bytes))
}

/// The font of a translation whose file names `first`: the player's file of that name, else the built-in font of that
/// name, else what [`find_font`] finds.
fn font_for(places: &[PathBuf], first: Option<&str>) -> Option<Font> {
    let found = find_font(places, first);
    let named = |path: &PathBuf| {
        let rank =
            path.file_name().and_then(|name| name.to_str()).and_then(|n| font_rank(n, first));
        rank.is_some_and(|rank| rank < 2)
    };
    match found {
        Some(path) if named(&path) => Some(Font::File(path)),
        found => first.and_then(built_in).or_else(|| found.map(Font::File)),
    }
}

/// The font of `language` in `places`: the one its translation's `#font` names first, else as the search has
/// always been (see [`font_for`]).
fn font_of(places: &[PathBuf], language: Language) -> Option<Font> {
    let first = table_file(language)
        .and_then(|file| find_in(places, &file))
        .and_then(|path| Header::read(&path).ok().flatten())
        .and_then(|header| header.font);
    font_for(places, first.as_deref())
}

/// The bytes of `font`; `None` when its file cannot be read (said in the log).
fn read_font(font: &Font) -> Option<Arc<[u8]>> {
    let path = match font {
        Font::BuiltIn(_, bytes) => return Some(Arc::from(*bytes)),
        Font::File(path) => path,
    };
    match std::fs::read(path) {
        Ok(bytes) => {
            log::info!("translation font: {}", path.display());
            Some(Arc::from(bytes))
        }
        Err(error) => {
            log::warn!("{}: {error}", path.display());
            None
        }
    }
}

/// The language chosen while the game runs (the Options' Language row), which the HD menus' font follows.
static CHOSEN: Mutex<Option<Language>> = Mutex::new(None);

/// The text is now drawn in `language`: see [`cjk_font`].
pub fn choose_font(language: Language) {
    *CHOSEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(language);
}

/// The language chosen since the run started, if one was: the windows make their fonts again when it changes.
pub fn chosen_font() -> Option<Language> {
    *CHOSEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The bytes of the font of the language of the text (the one chosen in the run, else the command line's, else the
/// PC file's; see [`font_of`]), each read on first use; `None` when there is none (said once in the log). The HD menus
/// take it as a fallback of their font, and the languages' names are drawn with it.
pub fn cjk_font() -> Option<Arc<[u8]>> {
    let language = chosen_font()
        .unwrap_or_else(|| effective(&crate::options::read_settings().unwrap_or_default()));
    looked_up_for(&FONT, language, || {
        let Some(font) = font_of(&places(), language) else {
            log::info!(
                "no fonts/NotoSansHK-*.otf (or the font a translation names) in the data folder: no translation \
                 can be drawn"
            );
            return None;
        };
        read_font(&font)
    })
}

/// The overlay that draws the translation of `language` over the game's message windows and the names in its tile
/// maps (`ssd_hd::translate`), read from the canonical ROM `rom`, with the language's font ([`font_of`]): `None` for
/// English, and without the translation or a font (the text stays English).
pub fn overlay(language: Language, rom: &[u8]) -> Option<Arc<Overlay>> {
    let table = translation(language)?;
    let Some(font) = font_of(&places(), language) else {
        log::warn!("no font for {}: the text stays English", language.code());
        return None;
    };
    let face = looked_up_for(&FACES, font.clone(), || {
        let bytes = read_font(&font)?;
        match ChineseFace::new(bytes.to_vec()) {
            Ok(face) => Some(Arc::new(face)),
            Err(error) => {
                log::warn!("the font {font:?} cannot be read ({error}): the text stays English");
                None
            }
        }
    })?;
    let names = ssd_catalogue::engine::screen_names(rom, &table);
    Some(Arc::new(Overlay::new(table, face).with_names(names)))
}

/// The tests that set the process-wide override (or depend on it) hold this lock.
#[cfg(test)]
pub(crate) static LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up translation's text: a header, then the columns and one made-up row.
    fn made_up(header: &str) -> String {
        format!("{header}key\tzh\nnothing:1\t甲\n")
    }

    #[test]
    fn the_command_line_wins_over_the_file_and_english_is_the_default() {
        let _guard = LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        configure(None);
        let mut values = Values::new();
        assert_eq!(effective(&values), Language::ENGLISH);
        Language::ZH_HK.store(&mut values);
        assert_eq!(effective(&values), Language::ZH_HK);
        configure(Some(Language::ENGLISH));
        assert_eq!(effective(&values), Language::ENGLISH);
        configure(None);
    }

    #[test]
    fn each_language_has_files_named_by_its_code_and_english_has_none() {
        assert_eq!(table_file(Language::ENGLISH), None);
        assert_eq!(ui_file(Language::ENGLISH), None);
        assert_eq!(table_file(Language::ZH_HK).as_deref(), Some("zh-hk.tsv"), "as it always was");
        assert_eq!(ui_file(Language::ZH_HK).as_deref(), Some("ui-zh-hk.tsv"));
        let made_up = Language::from_code("xx").unwrap();
        assert_eq!(table_file(made_up).as_deref(), Some("xx.tsv"));
        assert_eq!(ui_file(made_up).as_deref(), Some("ui-xx.tsv"));
    }

    #[test]
    fn the_translation_is_read_from_the_first_folder_that_has_it_and_english_reads_none() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let places = [first.path().to_path_buf(), second.path().to_path_buf()];
        let file = table_file(Language::ZH_HK).unwrap();
        assert_eq!(find_in(&places, &file), None);
        std::fs::write(second.path().join(&file), "key\tzh\na\t甲\n").unwrap();
        assert_eq!(find_in(&places, &file), Some(second.path().join(&file)));
        std::fs::write(first.path().join(&file), "key\tzh\n").unwrap();
        assert_eq!(find_in(&places, &file), Some(first.path().join(&file)));
        assert_eq!(translation(Language::ENGLISH), None);
    }

    #[test]
    fn every_translation_in_the_folders_is_found_named_by_its_header_or_its_code_sorted_by_code() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let places = [first.path().to_path_buf(), second.path().to_path_buf()];
        let write = |dir: &tempfile::TempDir, name: &str, text: &str| {
            std::fs::write(dir.path().join(name), text).unwrap();
        };
        write(&first, "zz.tsv", &made_up(""));
        write(&first, "zh-hk.tsv", &made_up(""));
        write(&first, "xx.tsv", &made_up("#name\t測試語\n#font\tMadeUpSans\n"));
        write(&second, "xx.tsv", &made_up("#name\tSecond\n"));
        write(&second, "yy.tsv", &made_up("#name\tWhy\n"));
        write(&first, "ui-xx.tsv", "Talk\t說\n");
        write(&first, "en.tsv", &made_up(""));
        write(&first, "notes.tsv", "what\twhy\n");
        write(&first, "Upper.tsv", &made_up(""));
        write(&first, "xx.txt", &made_up(""));
        let found = found_in(&places);
        let codes: Vec<&str> = found.iter().map(|known| known.locale.language.code()).collect();
        assert_eq!(
            codes,
            ["xx", "yy", "zh-hk", "zz"],
            "sorted by code, the files that are languages"
        );
        let names: Vec<&str> = found.iter().map(|known| known.locale.name.as_str()).collect();
        assert_eq!(
            names,
            ["測試語", "Why", "繁體中文（香港）", "zz"],
            "the header's, else the code"
        );
        assert_eq!(found[0].font.as_deref(), Some("MadeUpSans"), "the first place's file");
        assert_eq!(found[1].font, None);
    }

    #[test]
    fn a_translation_is_offered_only_with_a_font_to_draw_it() {
        let dir = tempfile::tempdir().unwrap();
        let places = [dir.path().to_path_buf()];
        std::fs::write(dir.path().join("xx.tsv"), made_up("#font\tMadeUpSans\n")).unwrap();
        let names: Vec<String> = offered_in(&places).into_iter().map(|l| l.name).collect();
        assert_eq!(names.len(), 1, "listed, so that the player knows why");
        assert!(names[0].ends_with("missing font MadeUpSans"), "{names:?}");
        let fonts = dir.path().join("fonts");
        std::fs::create_dir(&fonts).unwrap();
        std::fs::write(fonts.join("MadeUpSans-Regular.ttf"), b"x").unwrap();
        let offered = offered_in(&places);
        assert_eq!(offered, [Locale::unnamed(Language::from_code("xx").unwrap())]);
        std::fs::write(dir.path().join("zh-hk.tsv"), made_up("")).unwrap();
        let hong_kong = offered_in(&places).pop().unwrap().name;
        assert!(hong_kong.ends_with("missing font NotoSansHK"), "{hong_kong}");
        std::fs::write(fonts.join("NotoSansTC-Regular.otf"), b"x").unwrap();
        let codes: Vec<&str> =
            offered_in(&places).iter().map(|locale| locale.language.code()).collect();
        assert_eq!(codes, ["xx", "zh-hk"]);
    }

    #[test]
    fn the_menus_table_is_the_players_file_of_the_language_and_english_reads_none() {
        let dir = tempfile::tempdir().unwrap();
        let places = [dir.path().to_path_buf()];
        assert!(read_ui_text(&places, "ui-xx.tsv").is_none(), "no file: the menus stay English");
        std::fs::write(
            dir.path().join("ui-xx.tsv"),
            "# made up\nTalk\t對話\nPage {}/{}\t第{}/{}頁\n",
        )
        .unwrap();
        assert!(read_ui_text(&places, "ui-zh-hk.tsv").is_none(), "the file of another language");
        let table = read_ui_text(&places, "ui-xx.tsv").unwrap();
        assert_eq!(table.len(), 2);
        assert_eq!(table.get("Page 1/2").as_deref(), Some("第1/2頁"));
        assert!(ui_text(Language::ENGLISH).is_none());
    }

    #[test]
    fn the_font_a_translation_names_comes_first_then_noto_sans_hk_then_tc() {
        assert_eq!(font_rank("NotoSansHK-Regular.otf", None), Some(2));
        assert_eq!(font_rank("NotoSansHK-Bold.ttf", None), Some(3));
        assert_eq!(font_rank("NotoSansTC-Regular.ttf", None), Some(4));
        assert_eq!(font_rank("NotoSansHK-Regular.woff2", None), None);
        assert_eq!(font_rank("OFL.txt", None), None);
        assert_eq!(font_rank("MadeUpSans-Regular.otf", None), None, "named by no translation");
        assert_eq!(font_rank("MadeUpSans-Regular.otf", Some("madeupsans")), Some(0), "any case");
        assert_eq!(font_rank("NotoSansTC-Medium.otf", Some("NotoSansTC")), Some(1));
        assert_eq!(
            font_rank("NotoSansTC-Regular.otf", Some("")),
            Some(4),
            "an empty name: as before"
        );
        let dir = tempfile::tempdir().unwrap();
        let fonts = dir.path().join("fonts");
        std::fs::create_dir(&fonts).unwrap();
        let places = [dir.path().to_path_buf()];
        assert_eq!(find_font(&places, None), None);
        for name in ["NotoSansTC-Regular.otf", "NotoSansHK-Medium.otf", "OFL.txt"] {
            std::fs::write(fonts.join(name), b"x").unwrap();
        }
        assert_eq!(find_font(&places, None), Some(fonts.join("NotoSansHK-Medium.otf")));
        assert_eq!(
            find_font(&places, Some("NotoSansTC")),
            Some(fonts.join("NotoSansTC-Regular.otf"))
        );
        assert_eq!(
            find_font(&places, Some("MadeUpSans")),
            Some(fonts.join("NotoSansHK-Medium.otf")),
            "the font named is missing: the search as before"
        );
        std::fs::write(dir.path().join("xx.tsv"), made_up("#font\tNotoSansTC\n")).unwrap();
        std::fs::write(dir.path().join("zh-hk.tsv"), made_up("")).unwrap();
        let xx = Language::from_code("xx").unwrap();
        let file = |name: &str| Some(Font::File(fonts.join(name)));
        assert_eq!(font_of(&places, xx), file("NotoSansTC-Regular.otf"));
        assert_eq!(font_of(&places, Language::ZH_HK), file("NotoSansHK-Medium.otf"));
        // A font built into the game needs no file of the player's.
        assert!(matches!(
            font_for(&places, Some("DotGothic16")),
            Some(Font::BuiltIn("dotgothic16", _))
        ));
        assert!(matches!(font_for(&[], Some("sharetechmono")), Some(Font::BuiltIn(..))));
    }

    #[test]
    fn a_translation_under_a_name_that_is_no_code_is_named_with_the_code_it_should_have() {
        assert_eq!(suggested_name("zh_TW.tsv").as_deref(), Some("zh-tw.tsv"));
        assert_eq!(suggested_name("ZH-HK.tsv").as_deref(), Some("zh-hk.tsv"));
        assert_eq!(suggested_name("xx_yy.tsv").as_deref(), Some("xx-yy.tsv"));
        assert_eq!(suggested_name("zh.hk.tsv").as_deref(), Some("zh-hk.tsv"));
        assert_eq!(suggested_name("zh-tw.tsv"), None, "a code already");
        assert_eq!(suggested_name("en.tsv"), None, "English is built in");
        assert_eq!(suggested_name("ui-zh-tw.tsv"), None, "the menus' words");
        assert_eq!(suggested_name("ui_zh_tw.tsv"), None, "the menus' words, misnamed");
        assert_eq!(suggested_name("123.tsv"), None, "no letter, so no code");
        assert_eq!(suggested_name("zh_TW.txt"), None, "not a table");
    }

    #[test]
    fn a_misnamed_translation_is_not_offered_beside_the_file_named_as_its_code() {
        let dir = tempfile::tempdir().unwrap();
        let places = [dir.path().to_path_buf()];
        std::fs::write(dir.path().join("zh_TW.tsv"), made_up("#name\tMisnamed\n")).unwrap();
        std::fs::write(dir.path().join("zh-tw.tsv"), made_up("#name\tRight\n")).unwrap();
        let found = found_in(&places);
        let codes: Vec<&str> = found.iter().map(|known| known.locale.language.code()).collect();
        assert_eq!(codes, ["zh-tw"], "the file named as a code is the language");
        assert_eq!(found[0].locale.name, "Right");
    }

    #[test]
    fn a_chapter_session_reads_its_messages_rows_and_the_main_story_the_plain_keys() {
        let _guard =
            crate::paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let _lang = LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", dir.path()) };
        let text = "key\tzh\nstr3:0xAD\t主線\nmsg:c1:1200\t第一章\nmsg:c2:460\t第二章\n";
        std::fs::write(dir.path().join("xx.tsv"), text).unwrap();
        let language = Language::from_code("xx").unwrap();
        configure(None);
        let read = |chapter: Option<&str>, messages: Vec<(u16, u8, u16)>| {
            configure_session(chapter.map(str::to_owned), messages);
            translation(language).unwrap().text("str3:0xAD").map(str::to_owned)
        };
        assert_eq!(read(Some("c1"), vec![(1200, 3, 0xAD)]).as_deref(), Some("第一章"));
        assert_eq!(read(Some("c2"), vec![(460, 3, 0xAD)]).as_deref(), Some("第二章"));
        assert_eq!(read(None, Vec::new()).as_deref(), Some("主線"), "the main story");
        configure_session(None, Vec::new());
        configure(None);
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }
}
