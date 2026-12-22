use ssd_oracle::{FsSaveStore, MemorySaveStore, SaveStore, write_atomic, write_atomic_all};

#[test]
fn fs_save_store_round_trips_and_overwrites() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = FsSaveStore::new(dir.path().join("nested").join("saves"), "game").unwrap();

    assert!(store.load("sav").unwrap().is_none(), "missing file is Ok(None), not an error");

    store.persist("sav", b"first").unwrap();
    assert_eq!(store.load("sav").unwrap().as_deref(), Some(b"first".as_slice()));

    store.persist("sav", b"second, longer").unwrap();
    assert_eq!(store.load("sav").unwrap().as_deref(), Some(b"second, longer".as_slice()));

    assert!(dir.path().join("nested").join("saves").join("game.sav").is_file());
    assert!(
        !dir.path().join("nested").join("saves").join("game.sav.tmp").exists(),
        "temporary file must not be left behind"
    );
}

#[test]
fn fs_save_store_reports_unreadable_files() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("game.sav")).unwrap();
    let mut store = FsSaveStore::new(dir.path().to_path_buf(), "game").unwrap();
    assert!(store.load("sav").is_err(), "a read error must not be reported as 'no save'");
}

#[test]
fn memory_save_store_round_trips() {
    let mut store = MemorySaveStore::default();
    assert!(store.load("sav").unwrap().is_none());
    store.persist("sav", b"abc").unwrap();
    assert_eq!(store.load("sav").unwrap().as_deref(), Some(b"abc".as_slice()));
}

#[test]
fn files_that_belong_together_are_all_written_or_none_is() {
    let dir = tempfile::tempdir().unwrap();
    let (first, second) = (dir.path().join("a").join("one"), dir.path().join("two"));
    write_atomic_all(&[(&first, b"1"), (&second, b"2")]).unwrap();
    assert_eq!(
        (std::fs::read(&first).unwrap(), std::fs::read(&second).unwrap()),
        (b"1".to_vec(), b"2".to_vec())
    );
    // The second cannot be written (a folder is where its temporary file goes): the first keeps what it had.
    std::fs::create_dir(dir.path().join("two.tmp")).unwrap();
    assert!(write_atomic_all(&[(&first, b"new"), (&second, b"new")]).is_err());
    assert_eq!(
        (std::fs::read(&first).unwrap(), std::fs::read(&second).unwrap()),
        (b"1".to_vec(), b"2".to_vec())
    );
    assert!(!dir.path().join("a").join("one.tmp").exists(), "no temporary file is left behind");
    assert!(write_atomic(&second, b"new").is_err());
}
