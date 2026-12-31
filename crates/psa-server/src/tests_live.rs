//! #130: opening a file for real data never brings sample data, also when it cannot be opened.

use crate::open_data;

#[test]
fn a_real_data_file_starts_empty_and_stays_that_way() {
    let dir = tempfile::tempdir().unwrap();
    for _ in 0..2 {
        let (d, note) = open_data(dir.path(), false);
        assert!(note.is_none(), "{note:?}");
        assert!(d.is_empty().unwrap(), "no clients");
        assert!(d.needs_setup().unwrap() && d.setup_people().unwrap().is_empty(), "nobody in it");
    }
}

#[test]
fn a_real_data_file_that_cannot_be_opened_shows_no_sample_data_and_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("psa.db");
    let junk = b"not a database, but somebody's file ".repeat(200);
    std::fs::write(&file, &junk).unwrap();
    let (d, note) = open_data(dir.path(), false);
    assert!(note.unwrap().contains("could not open the data file"));
    assert!(d.is_empty().unwrap() && d.setup_people().unwrap().is_empty(), "no sample clients or people");
    assert_eq!(std::fs::read(&file).unwrap(), junk, "the file is untouched");
}
