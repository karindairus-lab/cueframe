use super::*;
use crate::{checks::Scratch, desk::{Desk, FileAction}, model::Show};

#[test]
fn old_cueframe_show_opens_and_saves_in_place() {
    let dir = Scratch::new("legacy-ext");
    let path = dir.0.join("night.cueframe");
    files::save(&path, &Show::demo()).unwrap();
    let mut d = Desk::open_document(&path).unwrap();
    d.show.name = "Renamed".into();
    d.save_current();
    assert!(!d.dirty);
    assert_eq!(files::open(&path).unwrap().0.name, "Renamed");
    assert!(!dir.0.join("night.lumora").exists());
}

#[test]
fn new_shows_default_to_the_lumora_extension() {
    let mut d = Desk::default();
    d.ask_file(FileAction::Save);
    assert!(d.filename.ends_with(".lumora"));
}

#[test]
fn sacn_source_name_is_lumora() {
    let p = output::packet(output::Protocol::Sacn, 1, 1, &[1; 16], 100, false, &[0; 512]).unwrap();
    assert_eq!(&p[44..50], b"Lumora");
    assert!(p[50..108].iter().all(|b| *b == 0));
}
