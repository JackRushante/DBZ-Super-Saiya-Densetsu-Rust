//! The translation table read from a file: `tests/fixtures/zh-hk-sample.tsv`, a small table of made-up keys and
//! texts in the layout of `zh-hk.tsv` (none of it is the game's text).

use ssd_catalogue::translation::{Slot, Translation, page_key, render, string_key};
use std::path::Path;

fn sample() -> Translation {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/zh-hk-sample.tsv");
    Translation::read(&path).expect("the fixture reads")
}

#[test]
fn the_sample_file_reads_its_rows_and_leaves_out_an_empty_text() {
    let table = sample();
    assert_eq!(table.len(), 6);
    assert_eq!(table.text(&string_key(0, 0)), None, "help:0 has no text: English stays");
    assert_eq!(table.text("nothing:1"), None);
    assert_eq!(table.text(&page_key(&string_key(3, 0), 1)), Some("第二頁。"));
}

#[test]
fn a_same_row_reads_the_row_it_names() {
    let table = sample();
    assert_eq!(table.text("str3:0x01"), table.text("str3:0x00"));
    let text = render(table.text("str3:0x01").unwrap(), |_| String::new());
    assert_eq!(text, "這是一段測試文字，\n用來檢查換行。");
}

#[test]
fn the_slots_are_filled_and_the_engines_codes_left_out() {
    let table = sample();
    let text = render(table.text(&string_key(1, 0)).unwrap(), |slot| match slot {
        Slot::Name(1) => "甲".to_owned(),
        Slot::Name(2) => "乙".to_owned(),
        Slot::Number(1) => "42".to_owned(),
        _ => "?".to_owned(),
    });
    assert_eq!(text, "甲向乙\n發出42點攻擊！");
    assert_eq!(render(table.text("str2:0x001").unwrap(), |_| String::new()), "「你好！」");
}

#[test]
fn a_missing_file_is_an_error_not_a_panic() {
    assert!(Translation::read(Path::new("no/such/zh-hk.tsv")).is_err());
}

/// The made-up messages of two made-up chapters: message 1200 of `one` and message 460 of `two` are both narration
/// string 0xAD of their session, and 1201 and 470 both dialogue string 0x18B.
fn strings_of(chapter: &str) -> impl Fn(u16) -> Option<(u8, u16)> {
    let messages: &[(u16, u8, u16)] = match chapter {
        "one" => &[(1200, 3, 0xAD), (1201, 2, 0x18B)],
        "two" => &[(460, 3, 0xAD), (470, 2, 0x18B)],
        _ => &[],
    };
    move |id| messages.iter().find(|&&(message, ..)| message == id).map(|&(_, t, i)| (t, i))
}

/// A table with a plain key, the same string in two chapters keyed by their messages, and a second page.
const CHAPTERS: &str = "key\tzh\n\
    str3:0xAD\t主線\n\
    str2:0x170\t共用\n\
    msg:one:1200\t第一章\n\
    msg:one:1200/p2\t第一章第二頁\n\
    msg:two:460\t第二章\n\
    msg:two:470/p3\t第二章第三頁\n";

fn session(text: &str, chapter: Option<&str>) -> Translation {
    Translation::parse(text).unwrap().in_session(chapter, strings_of(chapter.unwrap_or("")))
}

#[test]
fn each_chapter_reads_its_own_messages_at_the_same_key() {
    let one = session(CHAPTERS, Some("one"));
    let two = session(CHAPTERS, Some("two"));
    assert_eq!(one.text("str3:0xAD"), Some("第一章"));
    assert_eq!(two.text("str3:0xAD"), Some("第二章"));
    assert_eq!(one.text("str3:0xAD/p2"), Some("第一章第二頁"), "a next page is `/p2`");
    assert_eq!(two.text("str3:0xAD/p2"), None, "the other chapter's second page is not this one's");
    assert_eq!(two.text("str2:0x18B/p3"), Some("第二章第三頁"));
    assert_eq!(one.text("str2:0x18B/p3"), None);
}

#[test]
fn the_plain_keys_stay_and_a_message_key_wins_over_the_plain_key_of_its_string() {
    let main = session(CHAPTERS, None);
    assert_eq!(main.text("str3:0xAD"), Some("主線"), "the main story reads the plain key");
    assert_eq!(main.text("str3:0xAD/p2"), None, "no chapter's message is the main story's");
    assert_eq!(main.len(), 2, "the main story keeps the plain keys alone");
    let one = session(CHAPTERS, Some("one"));
    assert_eq!(one.text("str2:0x170"), Some("共用"), "a plain key no message names stays");
    assert_eq!(one.text("str3:0xAD"), Some("第一章"), "the message's key is over the plain key");
    assert_eq!(one.len(), 3, "the plain keys and the chapter's two pages");
    let other = session(CHAPTERS, Some("three"));
    assert_eq!(other.text("str3:0xAD"), Some("主線"), "a chapter the file does not name");
}

#[test]
fn a_file_without_message_keys_reads_as_before_in_every_session() {
    let plain = "key\tzh\nstr3:0xAD\t主線\nstr3:0xAD/p2\t第二頁\nb\t{same:str3:0xAD}\n";
    let before = Translation::parse(plain).unwrap();
    for chapter in [None, Some("one"), Some("two")] {
        assert_eq!(session(plain, chapter), before, "{chapter:?}");
    }
    assert_eq!(sample().in_session(Some("one"), strings_of("one")), sample());
}

#[test]
fn a_message_key_that_names_nothing_is_left_out_like_an_unknown_key() {
    // Each row's text says what is wrong with its key.
    let text = "key\tzh\n\
        str3:0xAD\t主線\n\
        msg:three:1200\tno such chapter\n\
        msg:one:12x0\tan id that is not a number\n\
        msg:one:-1\ta negative id\n\
        msg:one:99999\tan id past 65535\n\
        msg:one:460\tanother chapter's message\n\
        msg:one\tno id\n\
        msg:one:\tan empty id\n\
        msg:0x0AB\ta key of text-dump's messages.tsv\n\
        msg:one:1201/p9\ta page past the message's end\n\
        msg:one:1201/p1\tthe first page has no page number\n\
        msg:one:1201/x\tnot a page\n\
        msg::1200\tno chapter\n";
    let one = session(text, Some("one"));
    assert_eq!(
        one.text("str3:0xAD"),
        Some("主線"),
        "no row of a key that names nothing replaces it"
    );
    assert_eq!(one.text("str2:0x18B"), None);
    // A page past the message's end is a key of a page the game never shows: it is never asked for.
    assert_eq!(one.len(), 2, "the plain key, and the key of the page past the message's end");
    assert_eq!(session(text, None).len(), 1);
}

#[test]
fn of_two_rows_of_one_message_page_the_later_is_kept() {
    let text = "key\tzh\nmsg:one:1200\t甲\nmsg:one:01200\t乙\nmsg:one:1201\t丙\nmsg:one:1201\t丁\n";
    let one = session(text, Some("one"));
    assert_eq!(one.text("str3:0xAD"), Some("乙"), "`01200` is message 1200");
    assert_eq!(one.text("str2:0x18B"), Some("丁"));
}

#[test]
fn a_message_key_wins_whether_it_comes_before_or_after_the_plain_key() {
    let after = "key\tzh\nstr3:0xAD\t主線\nmsg:one:1200\t第一章\n";
    let before = "key\tzh\nmsg:one:1200\t第一章\nstr3:0xAD\t主線\n";
    for text in [after, before] {
        assert_eq!(session(text, Some("one")).text("str3:0xAD"), Some("第一章"), "{text:?}");
        assert_eq!(session(text, None).text("str3:0xAD"), Some("主線"), "{text:?}");
    }
    assert_eq!(session(after, Some("one")), session(before, Some("one")));
}

#[test]
fn a_message_key_replaces_the_plain_key_page_by_page() {
    let text = "key\tzh\nstr3:0xAD\t主線\nstr3:0xAD/p2\t主線第二頁\nmsg:one:1200\t第一章\n";
    let one = session(text, Some("one"));
    assert_eq!(one.text("str3:0xAD"), Some("第一章"));
    assert_eq!(
        one.text("str3:0xAD/p2"),
        Some("主線第二頁"),
        "a page with no `msg:` row keeps the plain key"
    );
}
