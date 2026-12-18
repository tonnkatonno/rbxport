//! Experimental: a track tagged on a player goes into a playlist too.
//!
//! A player's TAG TRACK/REMOVE button asks the library's database server to
//! put the track in the Tag List, or to take it out (`0x3002`, see
//! [`rbl_link::Edit::Tag`]); [`crate::link`] writes that to the Tag List. With
//! a playlist marked here, the same press is made in that playlist as well, so
//! a playlist can be gathered from the player's side: one press per track.
//!
//! The Tag List keeps its own say. It is what the player draws as tagged, so
//! a press is seen to have worked, and it is answered first; the playlist
//! follows it, and a playlist that cannot take the track (deleted, or not a
//! playlist of tracks) leaves the Tag List edit as it was.

use std::collections::HashSet;
use std::sync::Arc;

use tauri::State;

use crate::commands::{refresh_after_edit, Touched};
use crate::state::AppState;

/// The playlist marked to take what players tag, and what went into it.
#[derive(Default)]
pub struct PlayerTag {
    /// The playlist's id, while one is marked.
    playlist: Option<String>,
    /// The tracks that went in because a player tagged them. Pressing the
    /// button on one again takes it out; a track the playlist already held,
    /// or that was put there by hand, stays where it is.
    put_in: HashSet<u32>,
}

impl PlayerTag {
    /// Marks `playlist`, or none. A different playlist starts afresh: what
    /// went into the old one is no business of the new. Whether the mark
    /// changed.
    pub fn mark(&mut self, playlist: Option<String>) -> bool {
        if self.playlist == playlist {
            return false;
        }
        self.playlist = playlist;
        self.put_in.clear();
        true
    }

    /// The marked playlist's id.
    pub fn playlist(&self) -> Option<String> {
        self.playlist.clone()
    }
}

/// The playlist that takes what a player tags; `None` for no playlist. The
/// window sends it when it starts and whenever the choice changes, so a mark
/// kept in its preferences is in force again after a restart.
#[tauri::command]
#[allow(clippy::needless_pass_by_value, reason = "Tauri's State extractor is injected by value")]
pub fn set_player_tag_playlist(state: State<'_, Arc<AppState>>, playlist: Option<String>) {
    let playlist = playlist.filter(|id| !id.is_empty());
    if state.player_tag.lock().mark(playlist.clone()) {
        tracing::info!(?playlist, "the playlist that takes what a player tags");
    }
}

/// A player has tagged `track`, or taken the tag off: do the same in the
/// marked playlist, if there is one. `notify` tells the window what changed.
///
/// Tagging puts the track on the end of the playlist unless it is there
/// already. Taking the tag off takes it out again only if it was this that
/// put it in: the button is a toggle on the player, and a second press on a
/// track that was in the playlist all along must not lose it.
pub fn follow(state: &AppState, notify: &dyn Fn(&'static str, serde_json::Value), track: u32, tagged: bool) {
    let Some(playlist) = state.player_tag.lock().playlist() else {
        return;
    };
    if !tagged && !state.player_tag.lock().put_in.remove(&track) {
        return;
    }
    let touched = Touched::Playlists;
    let event = touched.event();
    let content = [track.to_string()];
    let result = state.write_then(
        |writer| {
            if tagged {
                writer.add_tracks(&playlist, &content)
            } else {
                writer.remove_tracks(&playlist, &content)
            }
        },
        |db, changed| refresh_after_edit(state, db, touched).map(|generation| (changed.rows, generation)),
    );
    match result {
        Ok((rows, generation)) => {
            if tagged && rows > 0 {
                state.player_tag.lock().put_in.insert(track);
            }
            if rows > 0 {
                notify(event, generation.into());
            }
            tracing::info!(track, playlist, tagged, rows, "a track a player tagged went the same way in the marked playlist");
        }
        Err(error) => {
            tracing::warn!(%error, track, playlist, tagged, "a track a player tagged could not go the same way in the marked playlist");
        }
    }
}
