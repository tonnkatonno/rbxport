//! Folders kept in an order.
//!
//! Fork only. rekordbox's Sort Items puts a folder's lists in name order once: the next list made in the folder goes to the end,
//! and the folder is out of order again. A folder marked here is kept in the order the user chose (by name, or by the day each
//! list was made, either way round) as lists come and go, so one made later goes where the order puts it: the newest on top of a
//! folder kept newest first, and so for every list that something else makes in it, the searcher's automatic ones included.
//!
//! The mark is this app's own and the order is real: it is written as the folders' `Seq`, so the tree, a stick exported from here
//! and the players on the link all see it. The window keeps the marks in its preferences and sends them here when it starts and
//! whenever they change, as it does for [`crate::newest_first`], so a mark is in force again after a restart.
//!
//! A write that adds a list to a marked folder, takes one out of it or renames one in it is followed by the folder put in order,
//! by [`FolderOrders::watch`] and [`Watch::keep`] around every library write ([`crate::state::AppState::write`] and its kin).
//! Only that: a write that merely moves a list within its folder (dragging it, or Undo of a sort) is the user's to make, and
//! stays as made until the next list comes or goes.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::Arc;

use rbl_db::write::{ChildInfo, PlaylistMove, Writer};
use rbl_index::collate::NameCollator;
use tauri::State;

use crate::commands::{recorded_edit, Touched};
use crate::dto::EditHistoryDto;
use crate::error::AppResult;
use crate::state::{AppState, LibraryEdit};

/// The order a folder is kept in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderOrder {
    /// By name, A to Z, by the collation of the app's language.
    Name,
    /// By name, Z to A.
    NameReverse,
    /// By the day the list was made, the oldest first.
    Created,
    /// By the day the list was made, the newest first.
    CreatedReverse,
}

impl FolderOrder {
    /// The order a token names, as the window sends it: `name`, `-name`, `created` or `-created`. Anything else names none.
    #[must_use]
    pub fn parse(token: &str) -> Option<Self> {
        match token {
            "name" => Some(Self::Name),
            "-name" => Some(Self::NameReverse),
            "created" => Some(Self::Created),
            "-created" => Some(Self::CreatedReverse),
            _ => None,
        }
    }

    /// `a` against `b` in this order. A list made at no moment the library can read is the oldest there is; children that
    /// compare equal keep the places they had, as the sort that applies this is stable.
    fn compare(self, collator: &NameCollator, a: &ChildInfo, b: &ChildInfo) -> Ordering {
        match self {
            Self::Name => collator.compare(&a.name, &b.name),
            Self::NameReverse => collator.compare(&b.name, &a.name),
            Self::Created => made(a).cmp(&made(b)),
            Self::CreatedReverse => made(b).cmp(&made(a)),
        }
    }
}

/// When a list was made, in milliseconds since the epoch: a stamp with an offset is a moment, anything else is the oldest there is.
fn made(child: &ChildInfo) -> u64 {
    rbl_core::time::parse_millis(&child.created).unwrap_or(0)
}

/// The folders kept in an order, by folder id (`root` for the Playlists heading), and the language their names are compared in.
#[derive(Debug, Default)]
pub struct FolderOrders {
    orders: HashMap<String, FolderOrder>,
    language: Option<String>,
}

impl FolderOrders {
    /// Keeps exactly `orders`. Whether that differs from what was kept.
    pub fn set(&mut self, orders: HashMap<String, FolderOrder>, language: Option<String>) -> bool {
        if self.orders == orders && self.language == language {
            return false;
        }
        self.orders = orders;
        self.language = language;
        true
    }

    /// What the marked folders hold now, to be compared with what they hold after the write that is about to be made. Nothing
    /// to read, and so nothing to do afterwards, while no folder is marked.
    pub fn watch(&self, writer: &Writer) -> Watch {
        let folders = self
            .orders
            .iter()
            .filter_map(|(folder, order)| {
                let mut held = writer.child_names(folder).ok()?;
                held.sort();
                Some(Watched { folder: folder.clone(), order: *order, held })
            })
            .collect();
        Watch { folders, language: self.language.clone() }
    }
}

struct Watched {
    folder: String,
    order: FolderOrder,
    /// `(id, name)` of its children, by id: what is in the folder and what it is called, not where.
    held: Vec<(String, String)>,
}

/// The marked folders as they were before a write.
pub struct Watch {
    folders: Vec<Watched>,
    language: Option<String>,
}

impl Watch {
    /// Puts in order every watched folder that holds other lists, or lists called otherwise, than it did before the write. A
    /// folder the write left as it was is not touched, nor is one it only rearranged. Quiet when it cannot: the write it
    /// follows is done, and an order that could not be kept is not worth failing it for.
    pub fn keep(self, writer: &mut Writer) {
        if self.folders.is_empty() {
            return;
        }
        let collator = NameCollator::new(self.language.as_deref());
        for Watched { folder, order, held } in self.folders {
            let Ok(mut now) = writer.child_names(&folder) else { continue };
            now.sort();
            if now == held {
                continue;
            }
            match writer.order_children_with_undo(&folder, |a, b| order.compare(&collator, a, b)) {
                Ok((_, edit)) if !edit.is_empty() => tracing::info!(folder, ?order, "a folder was put back in its order"),
                Ok(_) => {}
                Err(error) => tracing::warn!(folder, ?order, %error, "a folder could not be put back in its order"),
            }
        }
    }
}

/// A move of `id` to `index` under `parent` ([`Writer::move_with_undo`]) that puts the folder it goes into in order at once, when
/// that folder is kept in an order, and records where the list ended up. Undo of a move checks that the list is where the move left
/// it, so a record that says "at index 1" of a folder that was then put in order, with the list at the top, would be refused.
///
/// The check after every write ([`Watch::keep`]) would put the folder in order just the same; this is for the commands that record
/// the move.
///
/// # Errors
/// Whatever the move refuses with.
pub fn move_keeping_orders(
    state: &AppState,
    writer: &mut Writer,
    id: &str,
    parent: &str,
    index: Option<usize>,
) -> Result<PlaylistMove, rbl_db::DbError> {
    let watch = state.folder_orders.lock().watch(writer);
    let (_, edit) = writer.move_with_undo(id, parent, index)?;
    watch.keep(writer);
    writer.settled_move(edit)
}

/// The folders to keep in an order, by id, with the token of the order (`name`, `-name`, `created`, `-created`), and the
/// language their names are compared in. An empty map keeps none. The window sends them when it starts and whenever the
/// choice changes; it does not put a folder in order itself, [`order_playlist_items`] does that.
#[tauri::command]
#[allow(clippy::needless_pass_by_value, reason = "Tauri's State extractor is injected by value")]
pub fn set_folder_orders(state: State<'_, Arc<AppState>>, orders: HashMap<String, String>, language: Option<String>) {
    let orders: HashMap<String, FolderOrder> =
        orders.into_iter().filter_map(|(folder, token)| FolderOrder::parse(&token).map(|order| (folder, order))).collect();
    if state.folder_orders.lock().set(orders, language) {
        tracing::info!("the folders kept in an order changed");
    }
}

/// Order by on a folder, or on the Playlists heading (`folder` is `"root"`): its children put in `order` now, as one Undo step.
/// The window keeps the folder in that order from here on ([`set_folder_orders`]).
#[tauri::command]
pub async fn order_playlist_items<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: State<'_, Arc<AppState>>,
    folder: String,
    order: String,
    language: Option<String>,
) -> AppResult<EditHistoryDto> {
    let order = FolderOrder::parse(&order)
        .ok_or_else(|| crate::error::AppError::new(crate::error::ErrorKind::Malformed, "That is not an order a folder can be kept in."))?;
    recorded_edit(app, state, "order_playlist_items", Touched::Playlists, "Order Items", move |w| {
        let collator = NameCollator::new(language.as_deref());
        w.order_children_with_undo(&folder, |a, b| order.compare(&collator, a, b)).map(|(_, edit)| LibraryEdit::SortPlaylists(edit))
    })
    .await
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use rbl_db::write::ROOT;

    /// A state over a fixture library, and the folder `Home` in it with these lists, each made at the moment given.
    fn state_with(lists: &[(&str, &str)]) -> (tempfile::TempDir, AppState, String) {
        let dir = tempfile::tempdir().unwrap();
        let location = rbl_db::fixture::build(dir.path(), rbl_db::fixture::Shape::default()).unwrap();
        let db = rbl_db::Library::open(location.clone(), rbl_db::OpenMode::ReadOnly).unwrap();
        let (library, _) = rbl_index::load(&db).unwrap();
        let state = AppState::with_backups(dir.path().join("backups"));
        state.set_library(library, false, db.schema().db_version, 0, location);
        let home = state
            .write(|w| {
                let home = w.create_folder("Home", ROOT)?;
                for (name, stamp) in lists {
                    let id = w.create_playlist(name, &home)?;
                    w.library().connection().execute(
                        "UPDATE djmdPlaylist SET created_at = ?1 WHERE ID = ?2",
                        rusqlite::params![stamp, id],
                    )?;
                }
                Ok(home)
            })
            .unwrap();
        (dir, state, home)
    }

    fn names(state: &AppState, folder: &str) -> Vec<String> {
        state.write(|w| Ok(w.child_names(folder)?.into_iter().map(|(_, name)| name).collect())).unwrap()
    }

    fn keep(state: &AppState, folder: &str, token: &str) {
        let order = FolderOrder::parse(token).unwrap();
        state.folder_orders.lock().set(HashMap::from([(folder.to_owned(), order)]), None);
    }

    fn make(state: &AppState, folder: &str, name: &str) {
        state.write(|w| w.create_playlist(name, folder)).unwrap();
    }

    #[test]
    fn the_tokens_the_window_sends_name_the_four_orders_and_nothing_else() {
        assert_eq!(FolderOrder::parse("name"), Some(FolderOrder::Name));
        assert_eq!(FolderOrder::parse("-name"), Some(FolderOrder::NameReverse));
        assert_eq!(FolderOrder::parse("created"), Some(FolderOrder::Created));
        assert_eq!(FolderOrder::parse("-created"), Some(FolderOrder::CreatedReverse));
        for other in ["", "manual", "Name", "created-", "--created", "date"] {
            assert_eq!(FolderOrder::parse(other), None, "{other:?}");
        }
    }

    #[test]
    fn setting_the_same_marks_again_changes_nothing() {
        let mut marks = FolderOrders::default();
        let one = || HashMap::from([("7".to_owned(), FolderOrder::CreatedReverse)]);
        assert!(!marks.set(HashMap::new(), None));
        assert!(marks.set(one(), None));
        assert!(!marks.set(one(), None));
        assert!(marks.set(one(), Some("hu".to_owned())), "the language the names are compared in is part of it");
        assert!(marks.set(HashMap::new(), Some("hu".to_owned())));
    }

    #[test]
    fn a_list_made_in_a_folder_kept_newest_first_goes_to_the_top() {
        let (_dir, state, home) = state_with(&[
            ("old", "2025-01-01 00:00:00.000 +00:00"),
            ("older", "2024-01-01 00:00:00.000 +00:00"),
        ]);
        keep(&state, &home, "-created");
        // Without a mark a new list goes to the end; with one it is the newest there is, so the first.
        make(&state, &home, "fresh");
        assert_eq!(names(&state, &home), ["fresh", "old", "older"]);
        make(&state, &home, "fresher");
        assert_eq!(names(&state, &home), ["fresher", "fresh", "old", "older"]);
    }

    #[test]
    fn a_folder_kept_oldest_first_keeps_a_new_list_at_the_end() {
        let (_dir, state, home) = state_with(&[
            ("second", "2025-01-01 00:00:00.000 +00:00"),
            ("first", "2024-01-01 00:00:00.000 +00:00"),
        ]);
        keep(&state, &home, "created");
        make(&state, &home, "third");
        assert_eq!(names(&state, &home), ["first", "second", "third"]);
    }

    #[test]
    fn without_a_mark_a_new_list_goes_to_the_end_as_before() {
        let (_dir, state, home) = state_with(&[("b", "2025-01-01 00:00:00.000 +00:00"), ("a", "2026-01-01 00:00:00.000 +00:00")]);
        make(&state, &home, "c");
        assert_eq!(names(&state, &home), ["b", "a", "c"]);
        // A mark on another folder is no mark on this one.
        keep(&state, "999999999", "name");
        make(&state, &home, "A late one");
        assert_eq!(names(&state, &home), ["b", "a", "c", "A late one"]);
    }

    #[test]
    fn a_folder_kept_by_name_puts_a_new_list_in_its_place_and_follows_a_rename() {
        let (_dir, state, home) = state_with(&[("alpha", "2025-01-01 00:00:00.000 +00:00"), ("charlie", "2025-01-02 00:00:00.000 +00:00")]);
        keep(&state, &home, "name");
        make(&state, &home, "bravo");
        assert_eq!(names(&state, &home), ["alpha", "bravo", "charlie"]);
        let bravo = state.write(|w| Ok(w.child_names(&home)?.remove(1).0)).unwrap();
        state.write(|w| w.rename(&bravo, "delta")).unwrap();
        assert_eq!(names(&state, &home), ["alpha", "charlie", "delta"]);
        keep(&state, &home, "-name");
        make(&state, &home, "echo");
        assert_eq!(names(&state, &home), ["echo", "delta", "charlie", "alpha"]);
    }

    #[test]
    fn a_list_taken_out_or_moved_in_is_handled_too() {
        let (_dir, state, home) = state_with(&[("a", "2025-01-01 00:00:00.000 +00:00"), ("b", "2025-02-01 00:00:00.000 +00:00")]);
        keep(&state, &home, "-created");
        let loose = state.write(|w| w.create_playlist("loose", ROOT)).unwrap();
        // Moved in at the end: it was made after the others, so it is the newest and goes first.
        state.write(|w| w.move_to(&loose, &home, None)).unwrap();
        assert_eq!(names(&state, &home), ["loose", "b", "a"]);
    }

    #[test]
    fn a_write_that_only_rearranges_the_folder_is_left_as_made() {
        let (_dir, state, home) = state_with(&[
            ("a", "2025-01-01 00:00:00.000 +00:00"),
            ("b", "2025-02-01 00:00:00.000 +00:00"),
            ("c", "2025-03-01 00:00:00.000 +00:00"),
        ]);
        keep(&state, &home, "-created");
        make(&state, &home, "d");
        assert_eq!(names(&state, &home), ["d", "c", "b", "a"]);
        // The user drags "a" to the top: nothing came or went, so the folder stays as it is dragged...
        let a = state.write(|w| Ok(w.child_names(&home)?.pop().unwrap().0)).unwrap();
        state.write(|w| w.move_to(&a, &home, Some(0))).unwrap();
        assert_eq!(names(&state, &home), ["a", "d", "c", "b"]);
        // ...and an unrelated write does not put it back...
        state.write(|w| w.set_rating(&rbl_db::fixture::track_id(1), 3)).unwrap();
        assert_eq!(names(&state, &home), ["a", "d", "c", "b"]);
        // ...until the next list comes.
        make(&state, &home, "e");
        assert_eq!(names(&state, &home), ["e", "d", "c", "b", "a"]);
    }

    #[test]
    fn the_playlists_heading_can_be_kept_in_order_too() {
        let (_dir, state, _home) = state_with(&[]);
        keep(&state, ROOT, "name");
        make(&state, ROOT, "AAA first");
        make(&state, ROOT, "zzz last");
        let top = names(&state, ROOT);
        let mut sorted = top.clone();
        sorted.sort_by_key(|name| name.to_lowercase());
        assert_eq!(top, sorted);
    }

    #[test]
    fn a_folder_that_is_gone_or_a_list_that_is_no_folder_is_no_harm() {
        let (_dir, state, home) = state_with(&[("a", "2025-01-01 00:00:00.000 +00:00")]);
        let list = state.write(|w| Ok(w.child_names(&home)?.remove(0).0)).unwrap();
        state.folder_orders.lock().set(
            HashMap::from([("999999999".to_owned(), FolderOrder::Name), (list, FolderOrder::Name), (home.clone(), FolderOrder::CreatedReverse)]),
            None,
        );
        make(&state, &home, "b");
        assert_eq!(names(&state, &home), ["b", "a"], "the others did not stop the one that could be kept");
    }

    fn id_of(state: &AppState, folder: &str, name: &str) -> String {
        state.write(|w| Ok(w.child_names(folder)?.into_iter().find(|(_, n)| n == name).unwrap().0)).unwrap()
    }

    #[test]
    fn a_list_with_no_moment_the_library_can_read_is_the_oldest_there_is() {
        // Made at no moment: nothing stored, or a stamp with no offset, which is no moment since it is no zone.
        let (_dir, state, home) = state_with(&[
            ("blank", ""),
            ("no offset", "2025-06-01 12:00:00"),
            ("dated", "2025-01-01 00:00:00.000 +00:00"),
        ]);
        keep(&state, &home, "-created");
        make(&state, &home, "fresh");
        // The two with no moment keep the places they had, last.
        assert_eq!(names(&state, &home), ["fresh", "dated", "blank", "no offset"]);
        keep(&state, &home, "created");
        make(&state, &home, "fresher");
        assert_eq!(names(&state, &home), ["blank", "no offset", "dated", "fresh", "fresher"]);
    }

    #[test]
    fn a_list_deleted_from_a_kept_folder_puts_what_is_left_back_in_order() {
        let (_dir, state, home) = state_with(&[
            ("a", "2025-01-01 00:00:00.000 +00:00"),
            ("b", "2025-02-01 00:00:00.000 +00:00"),
            ("c", "2025-03-01 00:00:00.000 +00:00"),
        ]);
        keep(&state, &home, "-created");
        make(&state, &home, "d");
        let a = id_of(&state, &home, "a");
        state.write(|w| w.move_to(&a, &home, Some(0))).unwrap();
        assert_eq!(names(&state, &home), ["a", "d", "c", "b"], "dragged by hand");
        // One goes: the folder is put in order, the hand-made arrangement with it.
        let c = id_of(&state, &home, "c");
        state.write(|w| w.delete_playlist(&c)).unwrap();
        assert_eq!(names(&state, &home), ["d", "b", "a"]);
    }

    #[test]
    fn a_list_moved_out_of_a_kept_folder_puts_what_is_left_back_in_order() {
        let (_dir, state, home) = state_with(&[
            ("a", "2025-01-01 00:00:00.000 +00:00"),
            ("b", "2025-02-01 00:00:00.000 +00:00"),
            ("c", "2025-03-01 00:00:00.000 +00:00"),
        ]);
        keep(&state, &home, "created");
        let c = id_of(&state, &home, "c");
        state.write(|w| w.move_to(&c, &home, Some(0))).unwrap();
        assert_eq!(names(&state, &home), ["c", "a", "b"], "dragged by hand");
        let b = id_of(&state, &home, "b");
        state.write(|w| w.move_to(&b, ROOT, None)).unwrap();
        assert_eq!(names(&state, &home), ["a", "c"]);
    }

    #[test]
    fn undo_and_redo_of_a_creation_in_a_kept_folder_work_and_leave_it_in_order() {
        let (_dir, state, home) = state_with(&[
            ("a", "2025-01-01 00:00:00.000 +00:00"),
            ("b", "2025-02-01 00:00:00.000 +00:00"),
        ]);
        keep(&state, &home, "-created");
        // Made at the end, as the tree's menu makes it at the top: either way the order decides.
        let (_, edit) = state
            .write(|w| w.create_with_undo("fresh", &home, rbl_db::write::ATTRIBUTE_PLAYLIST, Some(0)))
            .unwrap();
        assert_eq!(names(&state, &home), ["fresh", "b", "a"]);
        state.write(|w| w.undo_creation(&edit)).unwrap();
        assert_eq!(names(&state, &home), ["b", "a"]);
        state.write(|w| w.redo_creation(&edit)).unwrap();
        assert_eq!(names(&state, &home), ["fresh", "b", "a"]);

        let (_, at_the_end) = state
            .write(|w| w.create_with_undo("last", &home, rbl_db::write::ATTRIBUTE_PLAYLIST, None))
            .unwrap();
        assert_eq!(names(&state, &home), ["last", "fresh", "b", "a"]);
        state.write(|w| w.undo_creation(&at_the_end)).unwrap();
        assert_eq!(names(&state, &home), ["fresh", "b", "a"]);
    }

    #[test]
    fn a_move_into_a_kept_folder_can_be_undone_and_done_again_where_the_order_put_it() {
        let (_dir, state, home) = state_with(&[
            ("a", "2025-01-01 00:00:00.000 +00:00"),
            ("b", "2025-02-01 00:00:00.000 +00:00"),
        ]);
        keep(&state, &home, "-created");
        let loose = state.write(|w| w.create_playlist("loose", ROOT)).unwrap();
        // Dropped at the end of the folder, which is the oldest place; being the newest, the order puts it first.
        let edit = state.write(|w| move_keeping_orders(&state, w, &loose, &home, Some(2))).unwrap();
        assert_eq!(names(&state, &home), ["loose", "b", "a"]);
        state.write(|w| w.undo_move(&edit)).expect("the record says where the list ended up, not where it was dropped");
        assert_eq!(names(&state, &home), ["b", "a"]);
        state.write(|w| w.redo_move(&edit)).unwrap();
        assert_eq!(names(&state, &home), ["loose", "b", "a"]);
    }

    #[test]
    fn a_move_that_is_recorded_without_settling_is_what_undo_would_refuse() {
        // What the settling is for: the plain move, followed by the check after the write, is refused by Undo.
        let (_dir, state, home) = state_with(&[
            ("a", "2025-01-01 00:00:00.000 +00:00"),
            ("b", "2025-02-01 00:00:00.000 +00:00"),
        ]);
        keep(&state, &home, "-created");
        let loose = state.write(|w| w.create_playlist("loose", ROOT)).unwrap();
        let (_, edit) = state.write(|w| w.move_with_undo(&loose, &home, Some(2))).unwrap();
        assert_eq!(names(&state, &home), ["loose", "b", "a"]);
        assert!(matches!(state.write(|w| w.undo_move(&edit)), Err(rbl_db::DbError::Conflict(_))));
        assert_eq!(names(&state, &home), ["loose", "b", "a"], "nothing was written");
    }

    #[test]
    fn a_move_into_a_folder_kept_in_no_order_is_recorded_as_it_was_made() {
        let (_dir, state, home) = state_with(&[("a", "2025-01-01 00:00:00.000 +00:00")]);
        let loose = state.write(|w| w.create_playlist("loose", ROOT)).unwrap();
        let edit = state.write(|w| move_keeping_orders(&state, w, &loose, &home, Some(0))).unwrap();
        assert_eq!(names(&state, &home), ["loose", "a"]);
        state.write(|w| w.undo_move(&edit)).unwrap();
        assert_eq!(names(&state, &home), ["a"]);
    }
}
