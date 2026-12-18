//! Intelligent playlists listed newest first.
//!
//! An intelligent playlist's rule says which tracks are in it, never in which
//! order, so the list opens in the library's own order: oldest added first.
//! For a list meant to show what came in lately that is the wrong end. A
//! playlist marked here is listed by the day its tracks were added instead,
//! newest first, and the tracks added on the same day keep the order they were
//! added in, the last one on top.
//!
//! The mark is rbxport's own: rekordbox stores no order for an intelligent
//! playlist, so there is nothing in the library to write it to. The window
//! keeps the marked ids in its preferences and sends them here when it starts
//! and whenever they change, as it does for the playlist that takes what a
//! player tags ([`crate::player_tag`]). The order applies where rbxport lists
//! the playlist: the browser, and the browse menus a player reaches over
//! LINK ([`crate::link`]). A stick exported from rekordbox keeps the library's
//! order, which is all rekordbox itself knows.

use std::collections::HashSet;
use std::sync::Arc;

use rbl_index::{Library, SortColumn, TrackSource, ViewSpec};
use tauri::State;

use crate::state::AppState;

/// The intelligent playlists listed newest first, by rekordbox id.
#[derive(Default)]
pub struct NewestFirst {
    playlists: HashSet<u64>,
}

impl NewestFirst {
    /// Marks exactly `playlists`. Whether that differs from what was marked.
    pub fn set(&mut self, playlists: HashSet<u64>) -> bool {
        if self.playlists == playlists {
            return false;
        }
        self.playlists = playlists;
        true
    }

    /// Whether the playlist with this rekordbox id is listed newest first.
    pub fn contains(&self, playlist: u64) -> bool {
        self.playlists.contains(&playlist)
    }

    /// `spec` as it is to be opened: a marked intelligent playlist asked for
    /// in its own order is asked for by the day its tracks were added, newest
    /// first.
    ///
    /// The header's `#` is "no sort", and for a list with no order of its own
    /// this is the order the list shows. Turning the sort off and on again
    /// must go back and forth between that and the other direction, so the
    /// direction flips with the column: ascending `#` is newest first,
    /// descending `#` is oldest first. Any other column the user sorts by
    /// is theirs, and is left alone, as is a search or a filter.
    pub fn order(&self, library: &Library, mut spec: ViewSpec) -> ViewSpec {
        if spec.sort != SortColumn::TrackNo {
            return spec;
        }
        let TrackSource::SmartPlaylist(index) = spec.source else {
            return spec;
        };
        if library.playlists().ids.get(index).is_some_and(|id| self.contains(*id)) {
            spec.sort = SortColumn::DateAdded;
            spec.descending = !spec.descending;
        }
        spec
    }
}

/// The intelligent playlists to list newest first, by id; none to clear the
/// mark. The window sends the list when it starts and whenever the choice
/// changes, so a mark kept in its preferences is in force again after a
/// restart. An id that is not a number names no playlist and is dropped.
///
/// A change reopens what is on screen: a list already open is in the order
/// it was opened in.
#[tauri::command]
#[allow(clippy::needless_pass_by_value, reason = "Tauri's State extractor is injected by value")]
pub fn set_newest_first_playlists<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: State<'_, Arc<AppState>>,
    playlists: Vec<String>,
) {
    let playlists: HashSet<u64> = playlists.iter().filter_map(|id| id.parse().ok()).collect();
    if !state.newest_first.lock().set(playlists) {
        return;
    }
    tracing::info!("the playlists listed newest first changed");
    let generation = state.invalidate_views();
    let _ = tauri::Emitter::emit(&app, "library:changed", generation);
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use rbl_index::TrackFilter;

    fn spec(source: TrackSource, sort: SortColumn, descending: bool) -> ViewSpec {
        ViewSpec { source, sort, descending, query: String::new(), filter: TrackFilter::default() }
    }

    fn marked(ids: &[u64]) -> NewestFirst {
        let mut marks = NewestFirst::default();
        marks.set(ids.iter().copied().collect());
        marks
    }

    /// A library with an intelligent playlist at index 0 (id 1000) and an
    /// ordinary one at index 1 (id 1001).
    fn library() -> Library {
        let mut library = rbl_index::testing::library_from(&[]);
        rbl_index::testing::add_smart_playlist(&mut library, "smart", "");
        rbl_index::testing::add_playlist(&mut library, "plain", &[]);
        library
    }

    #[test]
    fn setting_the_same_marks_again_changes_nothing() {
        let mut marks = NewestFirst::default();
        assert!(!marks.set(HashSet::new()));
        assert!(marks.set([1000].into_iter().collect()));
        assert!(!marks.set([1000].into_iter().collect()));
        assert!(marks.contains(1000) && !marks.contains(1001));
        assert!(marks.set(HashSet::new()));
        assert!(!marks.contains(1000));
    }

    #[test]
    fn a_marked_list_in_its_own_order_is_listed_by_the_day_added_newest_first() {
        let library = library();
        let marks = marked(&[1000]);
        let own = marks.order(&library, spec(TrackSource::SmartPlaylist(0), SortColumn::TrackNo, false));
        assert_eq!((own.sort, own.descending), (SortColumn::DateAdded, true));
        // The other direction of "no sort" is the opposite end of the same list.
        let reversed = marks.order(&library, spec(TrackSource::SmartPlaylist(0), SortColumn::TrackNo, true));
        assert_eq!((reversed.sort, reversed.descending), (SortColumn::DateAdded, false));
    }

    #[test]
    fn what_is_not_marked_or_not_in_its_own_order_is_left_alone() {
        let library = library();
        let marks = marked(&[1000]);
        // Not marked: the same intelligent playlist, once nothing marks it.
        let unmarked = NewestFirst::default().order(&library, spec(TrackSource::SmartPlaylist(0), SortColumn::TrackNo, false));
        assert_eq!((unmarked.sort, unmarked.descending), (SortColumn::TrackNo, false));
        // A column the user chose is theirs.
        let chosen = marks.order(&library, spec(TrackSource::SmartPlaylist(0), SortColumn::Bpm, false));
        assert_eq!((chosen.sort, chosen.descending), (SortColumn::Bpm, false));
        // Only an intelligent playlist has no order of its own.
        let plain = marked(&[1001]).order(&library, spec(TrackSource::Playlist(1), SortColumn::TrackNo, false));
        assert_eq!((plain.sort, plain.descending), (SortColumn::TrackNo, false));
        let all = marks.order(&library, spec(TrackSource::Collection, SortColumn::TrackNo, false));
        assert_eq!((all.sort, all.descending), (SortColumn::TrackNo, false));
        // An index past the end names nothing.
        let gone = marks.order(&library, spec(TrackSource::SmartPlaylist(9), SortColumn::TrackNo, false));
        assert_eq!((gone.sort, gone.descending), (SortColumn::TrackNo, false));
    }
}
