//! Cut, copy, and paste of frames.

use crate::*;

#[test]
fn copy_and_paste_put_a_frame_on_another_page_with_a_copy_of_its_map() {
    let mut h = pad();
    add_frame(&mut h);
    let first = frame(&h, 0);
    tap(&mut h, "Copy");
    atlas::add_page(h.state_mut());
    h.run_steps(2);
    assert!(open_page(&h).frames.is_empty());
    tap(&mut h, "Paste");
    let pasted = frame(&h, 0);
    assert_eq!(pasted.shape, first.shape);
    assert_eq!(pasted.center, first.center);
    assert_eq!(pasted.scale, first.scale);
    assert_eq!(h.state().atlas.selection, AtlasSelection::Frame(pasted.id));
    // The pasted frame shows a new map that is a copy of the first map.
    let atlas = &h.state().doc.project.atlas;
    assert_ne!(pasted.map, first.map);
    let (map, copy) = (
        atlas.map(first.map).unwrap(),
        atlas.map(pasted.map).unwrap(),
    );
    assert_eq!(copy.name, format!("{} copy", map.name));
    assert_eq!(copy.style, map.style);
    assert_eq!(copy.projection, map.projection);
    assert_eq!(copy.shown, map.shown);
}

#[test]
fn cut_removes_the_frame_and_paste_puts_it_back_each_in_one_undo_step() {
    let (_dir, s) = session_state();
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    let first = frame(&h, 0);
    h.state_mut().save_waiting().unwrap();
    tap(&mut h, "Cut");
    h.state_mut().save_waiting().unwrap();
    assert!(open_page(&h).frames.is_empty());
    assert!(control(&h, "Copy").is_none());
    tap(&mut h, "Paste");
    let pasted = frame(&h, 0);
    assert_eq!(pasted.shape, first.shape);
    assert!(h.state().doc.project.atlas.map(pasted.map).is_some());
    undo(&mut h);
    assert!(open_page(&h).frames.is_empty());
    undo(&mut h);
    assert_eq!(open_page(&h).frames, vec![first]);
}

#[test]
fn the_keys_cut_copy_and_paste_a_frame() {
    let mut h = pad();
    add_frame(&mut h);
    let first = frame(&h, 0);
    h.event(egui::Event::Copy);
    h.run_steps(2);
    atlas::add_page(h.state_mut());
    h.run_steps(2);
    h.event(egui::Event::Paste("Map".to_string()));
    h.run_steps(2);
    assert_eq!(frame(&h, 0).shape, first.shape);
    h.event(egui::Event::Cut);
    h.run_steps(2);
    assert!(open_page(&h).frames.is_empty());
    h.event(egui::Event::Paste("Map".to_string()));
    h.run_steps(2);
    assert_eq!(open_page(&h).frames.len(), 1);
}
