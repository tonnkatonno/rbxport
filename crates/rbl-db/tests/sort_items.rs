//! Sort Items (#443): a folder's children put in name order, in one write.
//!
//! Every test builds its own encrypted library in a tempdir; nothing here can
//! reach an installed library.
#![allow(clippy::pedantic, clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cmp::Ordering;

use rbl_db::fixture::{self, Shape};
use rbl_db::write::{Writer, ROOT};
use rbl_db::DbError;
use rusqlite::params;

struct Fixture {
    _dir: tempfile::TempDir,
    writer: Writer,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let location = fixture::build(dir.path(), Shape::default()).expect("build the fixture");
    let writer = Writer::open(location, dir.path().join("backups")).expect("open for writing");
    Fixture { _dir: dir, writer }
}

/// Stands in for the collator, which lives in `rbl-index`: case aside.
fn by_name(a: &str, b: &str) -> Ordering {
    a.to_lowercase().cmp(&b.to_lowercase())
}

impl Fixture {
    fn conn(&self) -> &rusqlite::Connection {
        self.writer.library().connection()
    }

    /// A parent's children, in the order the tree reads them.
    fn children(&self, parent: &str) -> Vec<String> {
        let mut stmt = self
            .conn()
            .prepare("SELECT ID FROM djmdPlaylist WHERE ParentID = ?1 AND rb_local_deleted = 0 ORDER BY Seq, ID")
            .unwrap();
        stmt.query_map(params![parent], |r| r.get(0)).unwrap().filter_map(Result::ok).collect()
    }

    fn names(&self, parent: &str) -> Vec<String> {
        let mut stmt = self
            .conn()
            .prepare("SELECT Name FROM djmdPlaylist WHERE ParentID = ?1 AND rb_local_deleted = 0 ORDER BY Seq, ID")
            .unwrap();
        stmt.query_map(params![parent], |r| r.get(0)).unwrap().filter_map(Result::ok).collect()
    }

    fn seqs(&self, parent: &str) -> Vec<i64> {
        let mut stmt = self
            .conn()
            .prepare("SELECT Seq FROM djmdPlaylist WHERE ParentID = ?1 AND rb_local_deleted = 0 ORDER BY Seq, ID")
            .unwrap();
        stmt.query_map(params![parent], |r| r.get(0)).unwrap().filter_map(Result::ok).collect()
    }

    /// A folder holding, in this order: "delta", a folder "Bravo" with two
    /// playlists of its own out of order, "alpha", "Charlie".
    fn unsorted_folder(&mut self) -> (String, String) {
        let home = self.writer.create_folder("Home", ROOT).unwrap();
        self.writer.create_playlist("delta", &home).unwrap();
        let bravo = self.writer.create_folder("Bravo", &home).unwrap();
        self.writer.create_playlist("zulu", &bravo).unwrap();
        self.writer.create_playlist("yankee", &bravo).unwrap();
        self.writer.create_playlist("alpha", &home).unwrap();
        self.writer.create_playlist("Charlie", &home).unwrap();
        (home, bravo)
    }
}

#[test]
fn sorts_one_level_with_folders_and_playlists_together() {
    let mut f = fixture();
    let (home, bravo) = f.unsorted_folder();
    let (changed, edit) = f.writer.sort_children_with_undo(&home, by_name).unwrap();
    assert!(!edit.is_empty());
    assert_eq!(changed.rows, 4);
    // rekordbox's sorter compares names only: the folder Bravo sorts among
    // the playlists rather than ahead of them.
    assert_eq!(f.names(&home), ["alpha", "Bravo", "Charlie", "delta"]);
    assert_eq!(edit.order(), f.children(&home).as_slice());
    // One level: the folder inside keeps its own order.
    assert_eq!(f.names(&bravo), ["zulu", "yankee"]);
    // Seq is contiguous from zero, as a move leaves it.
    assert_eq!(f.seqs(&home), [0, 1, 2, 3]);
}

#[test]
fn sorts_the_top_of_the_tree() {
    let mut f = fixture();
    f.writer.create_playlist("zz last", ROOT).unwrap();
    f.writer.create_playlist("AA first", ROOT).unwrap();
    f.writer.sort_children_with_undo(ROOT, by_name).unwrap();
    let names = f.names(ROOT);
    let mut expected = names.clone();
    expected.sort_by(|a, b| by_name(a, b));
    assert_eq!(names, expected);
    assert_eq!(names.first().map(String::as_str), Some("AA first"));
    assert_eq!(names.last().map(String::as_str), Some("zz last"));
}

#[test]
fn sorting_a_sorted_folder_again_writes_nothing() {
    let mut f = fixture();
    let (home, _) = f.unsorted_folder();
    f.writer.sort_children_with_undo(&home, by_name).unwrap();
    let order = f.children(&home);
    let usns: Vec<i64> = {
        let mut stmt = f.conn().prepare("SELECT rb_local_usn FROM djmdPlaylist WHERE ParentID = ?1 ORDER BY ID").unwrap();
        stmt.query_map(params![home], |r| r.get(0)).unwrap().filter_map(Result::ok).collect()
    };

    let (changed, again) = f.writer.sort_children_with_undo(&home, by_name).unwrap();
    assert!(again.is_empty(), "a sorted folder has nothing to undo");
    assert_eq!(changed.rows, 0);
    assert_eq!(f.children(&home), order);
    let usns_after: Vec<i64> = {
        let mut stmt = f.conn().prepare("SELECT rb_local_usn FROM djmdPlaylist WHERE ParentID = ?1 ORDER BY ID").unwrap();
        stmt.query_map(params![home], |r| r.get(0)).unwrap().filter_map(Result::ok).collect()
    };
    assert_eq!(usns_after, usns, "no row was touched");
}

#[test]
fn equal_names_keep_the_order_they_had() {
    let mut f = fixture();
    let home = f.writer.create_folder("Home", ROOT).unwrap();
    let b = f.writer.create_playlist("b", &home).unwrap();
    let first = f.writer.create_playlist("Same", &home).unwrap();
    let second = f.writer.create_playlist("same", &home).unwrap();
    f.writer.sort_children_with_undo(&home, by_name).unwrap();
    assert_eq!(f.children(&home), [b, first, second]);
}

#[test]
fn undo_puts_the_old_order_back_and_redo_sorts_again() {
    let mut f = fixture();
    let (home, _) = f.unsorted_folder();
    let before = f.children(&home);
    let (_, edit) = f.writer.sort_children_with_undo(&home, by_name).unwrap();
    let after = f.children(&home);

    f.writer.undo_sort(&edit).unwrap();
    assert_eq!(f.children(&home), before);
    assert_eq!(f.seqs(&home), [0, 1, 2, 3]);
    f.writer.redo_sort(&edit).unwrap();
    assert_eq!(f.children(&home), after);
}

#[test]
fn undo_is_refused_once_the_folder_holds_something_else() {
    let mut f = fixture();
    let (home, _) = f.unsorted_folder();
    let (_, edit) = f.writer.sort_children_with_undo(&home, by_name).unwrap();
    let extra = f.writer.create_playlist("added later", &home).unwrap();
    let now = f.children(&home);

    assert!(matches!(f.writer.undo_sort(&edit), Err(DbError::Conflict(_))));
    assert_eq!(f.children(&home), now, "nothing was written");
    assert!(now.contains(&extra));
}

#[test]
fn only_a_folder_or_the_top_can_be_sorted() {
    let mut f = fixture();
    let playlist = f.writer.create_playlist("Just a list", ROOT).unwrap();
    assert!(matches!(f.writer.sort_children_with_undo(&playlist, by_name), Err(DbError::WriteRefused(_))));
    assert!(matches!(f.writer.sort_children_with_undo("999999999", by_name), Err(DbError::WriteRefused(_))));
}

#[test]
fn a_failure_part_way_leaves_the_old_order() {
    let mut f = fixture();
    let (home, _) = f.unsorted_folder();
    let before = f.children(&home);
    let seqs = f.seqs(&home);
    // The third row's update fails, after two have been written in the
    // same transaction.
    let charlie: String = f
        .conn()
        .query_row("SELECT ID FROM djmdPlaylist WHERE Name = 'Charlie'", [], |r| r.get(0))
        .unwrap();
    f.conn()
        .execute_batch(&format!(
            "CREATE TRIGGER fail_sort BEFORE UPDATE OF Seq ON djmdPlaylist WHEN OLD.ID = '{charlie}'
             BEGIN SELECT RAISE(ABORT, 'injected failure'); END"
        ))
        .unwrap();

    assert!(f.writer.sort_children_with_undo(&home, by_name).is_err());
    assert_eq!(f.children(&home), before);
    assert_eq!(f.seqs(&home), seqs);
}

// ---------------------------------------------------------------- order by more than the name

/// The moment a list was made, as the order of a folder reads it: a stamp with an offset is a moment, anything else is the
/// oldest there is.
fn made(created: &str) -> u64 {
    rbl_core::time::parse_millis(created).unwrap_or(0)
}

impl Fixture {
    /// A folder with a list made at each of these moments, in this order of making (Seq follows it).
    fn folder_made_at(&mut self, lists: &[(&str, &str)]) -> (String, Vec<String>) {
        let home = self.writer.create_folder("Home", ROOT).unwrap();
        let mut ids = Vec::new();
        for (name, stamp) in lists {
            let id = self.writer.create_playlist(name, &home).unwrap();
            self.conn().execute("UPDATE djmdPlaylist SET created_at = ?1 WHERE ID = ?2", params![stamp, id]).unwrap();
            ids.push(id);
        }
        (home, ids)
    }
}

#[test]
fn a_folder_can_be_put_in_the_order_the_lists_were_made_newest_first() {
    let mut f = fixture();
    let (home, _) = f.folder_made_at(&[
        ("middle", "2026-03-01 10:00:00.000 +00:00"),
        ("oldest", "2025-12-31 23:59:59.999 +00:00"),
        ("newest", "2026-12-19 09:40:12.123 +00:00"),
    ]);
    let (changed, edit) = f.writer.order_children_with_undo(&home, |a, b| made(&b.created).cmp(&made(&a.created))).unwrap();
    assert!(!edit.is_empty());
    assert_eq!(changed.rows, 3);
    assert_eq!(f.names(&home), ["newest", "middle", "oldest"]);
    assert_eq!(f.seqs(&home), [0, 1, 2]);
    // And the other way round.
    f.writer.order_children_with_undo(&home, |a, b| made(&a.created).cmp(&made(&b.created))).unwrap();
    assert_eq!(f.names(&home), ["oldest", "middle", "newest"]);
}

#[test]
fn the_moment_is_read_with_its_offset_so_an_older_rows_local_time_is_not_mistaken_for_utc() {
    let mut f = fixture();
    // 09:00 at +02:00 is 07:00 UTC: earlier than 08:00 UTC, though "09:00" sorts after "08:00" as text.
    let (home, _) = f.folder_made_at(&[
        ("utc eight", "2026-05-05 08:00:00.000 +00:00"),
        ("local nine", "2026-05-05 09:00:00.000 +02:00"),
    ]);
    f.writer.order_children_with_undo(&home, |a, b| made(&b.created).cmp(&made(&a.created))).unwrap();
    assert_eq!(f.names(&home), ["utc eight", "local nine"]);
}

#[test]
fn lists_with_no_moment_or_the_same_moment_keep_the_places_they_had() {
    let mut f = fixture();
    let (home, ids) = f.folder_made_at(&[
        ("blank one", ""),
        ("new", "2026-12-19 09:40:12.123 +00:00"),
        ("blank two", ""),
        ("same", "2026-12-19 09:40:12.123 +00:00"),
    ]);
    f.writer.order_children_with_undo(&home, |a, b| made(&b.created).cmp(&made(&a.created))).unwrap();
    // The two made at the same moment first, in the order they were in; the two without one, the oldest there is, last.
    assert_eq!(f.children(&home), [ids[1].clone(), ids[3].clone(), ids[0].clone(), ids[2].clone()]);
}

#[test]
fn ordering_a_folder_that_is_in_order_writes_nothing_and_what_it_did_can_be_undone() {
    let mut f = fixture();
    let (home, _) = f.folder_made_at(&[
        ("a", "2026-01-01 00:00:00.000 +00:00"),
        ("b", "2026-02-01 00:00:00.000 +00:00"),
        ("c", "2026-03-01 00:00:00.000 +00:00"),
    ]);
    let (changed, edit) = f.writer.order_children_with_undo(&home, |a, b| made(&a.created).cmp(&made(&b.created))).unwrap();
    assert!(edit.is_empty() && changed.rows == 0, "already oldest first");

    let before = f.children(&home);
    let (_, edit) = f.writer.order_children_with_undo(&home, |a, b| made(&b.created).cmp(&made(&a.created))).unwrap();
    assert_ne!(f.children(&home), before);
    f.writer.undo_sort(&edit).unwrap();
    assert_eq!(f.children(&home), before);
    f.writer.redo_sort(&edit).unwrap();
    assert_eq!(f.names(&home), ["c", "b", "a"]);
}

#[test]
fn the_names_of_a_folders_children_are_read_in_tree_order_and_a_missing_folder_has_none() {
    let mut f = fixture();
    let (home, ids) = f.folder_made_at(&[("one", "2026-01-01 00:00:00.000 +00:00"), ("two", "2026-01-02 00:00:00.000 +00:00")]);
    assert_eq!(f.writer.child_names(&home).unwrap(), [(ids[0].clone(), "one".to_owned()), (ids[1].clone(), "two".to_owned())]);
    assert!(f.writer.child_names("999999999").unwrap().is_empty());
    assert!(f.writer.child_names(&ids[0]).unwrap().is_empty(), "a list has no children");
}

#[test]
fn sorting_by_name_is_the_same_order_as_before_the_order_by_was_added() {
    let mut f = fixture();
    let (home, _) = f.unsorted_folder();
    let (_, by_info) = f.writer.order_children_with_undo(&home, |a, b| by_name(&a.name, &b.name)).unwrap();
    f.writer.undo_sort(&by_info).unwrap();
    let (_, by_names) = f.writer.sort_children_with_undo(&home, by_name).unwrap();
    assert_eq!(by_names, by_info);
}

#[test]
fn a_long_folder_keeps_the_places_of_lists_that_compare_equal() {
    let mut f = fixture();
    // Forty lists made at two moments, one after the other: whatever way the sort goes about it, the lists of one moment stay in the
    // order they had among themselves, which is what lets a folder kept in an order keep the hand-made order of its ties.
    let lists: Vec<(String, &str)> = (0..40)
        .map(|i| (format!("list {i:02}"), if i % 2 == 0 { "2026-01-01 00:00:00.000 +00:00" } else { "2026-02-01 00:00:00.000 +00:00" }))
        .collect();
    let refs: Vec<(&str, &str)> = lists.iter().map(|(name, stamp)| (name.as_str(), *stamp)).collect();
    let (home, ids) = f.folder_made_at(&refs);
    f.writer.order_children_with_undo(&home, |a, b| made(&b.created).cmp(&made(&a.created))).unwrap();
    let newer: Vec<String> = ids.iter().enumerate().filter(|(i, _)| i % 2 == 1).map(|(_, id)| id.clone()).collect();
    let older: Vec<String> = ids.iter().enumerate().filter(|(i, _)| i % 2 == 0).map(|(_, id)| id.clone()).collect();
    assert_eq!(f.children(&home), [newer, older].concat());
}

#[test]
fn a_move_can_be_told_where_the_list_is_now() {
    let mut f = fixture();
    let (home, ids) = f.folder_made_at(&[
        ("a", "2026-01-01 00:00:00.000 +00:00"),
        ("b", "2026-02-01 00:00:00.000 +00:00"),
    ]);
    let loose = f.writer.create_playlist("loose", ROOT).unwrap();
    let (_, edit) = f.writer.move_with_undo(&loose, &home, Some(2)).unwrap();
    // Something puts the folder in another order, the newest first, and the list is no longer where it was put.
    f.writer.order_children_with_undo(&home, |a, b| made(&b.created).cmp(&made(&a.created))).unwrap();
    assert_eq!(f.children(&home).first(), Some(&loose));
    assert!(matches!(f.writer.undo_move(&edit), Err(DbError::Conflict(_))));
    let settled = f.writer.settled_move(edit).unwrap();
    f.writer.undo_move(&settled).unwrap();
    assert_eq!(f.children(&home), [ids[1].clone(), ids[0].clone()]);
    assert_eq!(f.children(ROOT).iter().filter(|id| **id == loose).count(), 1);
}
