//! Stems that make themselves: a track without them is loaded on a deck.
//!
//! A modded player takes a track's stems only when the track comes from the
//! stem player's USB, which holds the tracks that have them
//! (docs/reference/stems.md). This makes them for a track as soon as a deck
//! or a player of the application has it in (`rbl_link::Source::track_loaded`,
//! `deck_load`), and for one a deck tells it has played
//! (`rbl_link::Source::track_played`): the stem maker separates it and it goes
//! into the stem bank for LINK. A deck that still holds it and has not played
//! it is then sent it again (`rbl_link::LinkExport::hand_over_stems`); any
//! other takes the stems at its next load.
//!
//! One track at a time, the last one loaded first, and never while a run
//! someone asked for is going: the set that is playing comes first, and
//! Generate Stems after it. The stems go to the stem bank and to no stick
//! ([`Own`](super::Own)), and a track whose stems someone took off is let be.
//! `RBXPORT_AUTO_STEMS=0` turns it off.

use std::collections::{BTreeSet, VecDeque};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde_json::json;

use super::{ask_how, change_own, library_id, link_bank, read_marks, read_own, tool, write_link_bank, Running};
use crate::commands::source_audio;
use crate::link::LibraryEvents;
use crate::state::AppState;

/// `0` turns the stems that make themselves off.
const ENV: &str = "RBXPORT_AUTO_STEMS";
/// What the window hears about them, as `{ "text": …, "failed": … }`.
pub const EVENT: &str = "stems:auto";
/// How often a track looks whether the run in its way has ended.
const WAIT_STEP: Duration = Duration::from_secs(2);
/// How long it waits for that: a long Generate Stems is no reason to give up.
const WAIT_AT_MOST: Duration = Duration::from_secs(3 * 60 * 60);
/// How many turns a track gets when runs someone asks for keep taking over.
const TURNS: u32 = 4;

struct Queue {
    /// Loaded or played, and not looked at yet.
    waiting: VecDeque<u32>,
    /// Tracks whose stems were started in this run of the application, so a
    /// track that has them, or cannot have them, is not looked at at every
    /// load. One that failed for another reason is not in it: its next load
    /// tries again.
    started: BTreeSet<u32>,
    /// A thread is going through `waiting`.
    working: bool,
}

static QUEUE: Mutex<Queue> = Mutex::new(Queue { waiting: VecDeque::new(), started: BTreeSet::new(), working: false });

fn switched_off() -> bool {
    std::env::var(ENV).is_ok_and(|value| matches!(value.trim(), "0" | "off" | "false" | "no"))
}

/// A deck, or a player of the application, has `track` in. When it has no
/// stems they are made, before those of any track asked for earlier: this is
/// the one about to be heard.
pub fn loaded(state: &Arc<AppState>, events: LibraryEvents, track: u32) {
    ask(state, events, track, true);
}

/// A deck has played `track`. When it has no stems they are made.
pub fn played(state: &Arc<AppState>, events: LibraryEvents, track: u32) {
    ask(state, events, track, false);
}

/// Puts the track in the queue, at its front or its back, for a thread that
/// takes a track at a time. It does nothing more, as the player's request or
/// status this comes from has no time to lose.
fn ask(state: &Arc<AppState>, events: LibraryEvents, track: u32, first: bool) {
    if switched_off() {
        return;
    }
    {
        let mut queue = QUEUE.lock();
        if queue.started.contains(&track) {
            return;
        }
        line_up(&mut queue.waiting, track, first);
        if std::mem::replace(&mut queue.working, true) {
            return;
        }
    }
    let state = Arc::clone(state);
    let thread = std::thread::Builder::new().name("auto-stems".to_owned()).spawn(move || work(&state, &events));
    if let Err(error) = thread {
        tracing::warn!(%error, "stems that make themselves could not start");
        QUEUE.lock().working = false;
    }
}

/// Takes `track` into `waiting`: a `first` one ahead of all, wherever it was,
/// any other at the back unless it waits already.
fn line_up(waiting: &mut VecDeque<u32>, track: u32, first: bool) {
    let at = waiting.iter().position(|id| *id == track);
    if first {
        if let Some(at) = at {
            waiting.remove(at);
        }
        waiting.push_front(track);
    } else if at.is_none() {
        waiting.push_back(track);
    }
}

fn work(state: &AppState, events: &LibraryEvents) {
    loop {
        let next = {
            let mut queue = QUEUE.lock();
            let next = queue.waiting.pop_front();
            if next.is_none() {
                queue.working = false;
            }
            next
        };
        let Some(track) = next else { return };
        // One track's trouble must not stop the ones behind it.
        let turn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| make(state, events, track)));
        if turn.is_err() {
            tracing::error!(track, "stems that make themselves failed on a track");
            QUEUE.lock().started.remove(&track);
        }
    }
}

/// How a track's turn went.
enum Turn {
    /// Its stems are in the bank.
    Made,
    /// A run someone asked for took over; the track gets another turn.
    Stopped,
    /// Not made, and why, for the window; and whether that is trouble, which
    /// a track that cannot have stems (not 44.1 kHz, say) is not.
    Left(String, bool),
}

/// Whether a track has stems already, or someone does not want them.
fn settled(state: &AppState, library: u64, id: u64) -> bool {
    let marked = read_marks(state).get(&library).is_some_and(|ids| ids.contains(&id));
    marked || read_own(state).get(&library).is_some_and(|own| own.made.contains(&id) || own.declined.contains(&id))
}

fn make(state: &AppState, events: &LibraryEvents, number: u32) {
    let id = u64::from(number);
    let Ok(program) = tool() else { return };
    if link_bank(state).is_none() {
        return;
    }
    let (Ok(library), Ok(index)) = (library_id(state), state.library()) else { return };
    if settled(state, library, id) {
        return;
    }
    let Some(row) = index.row_of_id(id) else { return };
    let row = row as usize;
    let title = index.title.get(row).to_owned();
    let extras = state.read_db(|db| rbl_db::export_info::track_extras(db.connection(), &[id.to_string()])).ok();
    let alternates = extras.as_ref().and_then(|extras| extras.get(&id.to_string())).map_or(&[][..], |extra| &extra.alternate_paths[..]);
    let file = source_audio(index.folder_path.get(row), alternates);
    // A file that is not there now: its disk may be away. The next load asks again.
    if !file.is_absolute() || !file.is_file() {
        tracing::debug!(track = id, %title, "a loaded track's file is not there; no stems made");
        return;
    }
    if !QUEUE.lock().started.insert(number) {
        return;
    }
    tracing::info!(track = id, %title, "a track without stems was loaded or played; making them");
    for _ in 0..TURNS {
        let Some(running) = wait_for_turn() else { break };
        tell(events, &format!("Making stems for \"{title}\""), false);
        match turn(state, &program, library, id, &file, &running) {
            Turn::Made => {
                tracing::info!(track = id, %title, "stems made for a loaded or played track");
                tell(events, &format!("Stems ready for \"{title}\""), false);
                return;
            }
            Turn::Left(why, trouble) => {
                tracing::info!(track = id, %title, %why, "no stems for a loaded or played track");
                if trouble {
                    // What was wrong may be mended by its next load. A track that
                    // cannot have stems is not asked again, as nothing changes that.
                    QUEUE.lock().started.remove(&number);
                }
                tell(events, &format!("No stems for \"{title}\": {why}"), trouble);
                return;
            }
            Turn::Stopped => {
                // The run that took over comes first: let go of the turn, and
                // give it the time to claim it before this asks again.
                drop(running);
                std::thread::sleep(WAIT_STEP);
            }
        }
    }
    // Not made this time; its next load asks again.
    QUEUE.lock().started.remove(&number);
}

/// The turn: waits for the run in the way, if any, and has the run for itself.
fn wait_for_turn() -> Option<Running> {
    let began = Instant::now();
    loop {
        if let Some(running) = Running::begin_unasked() {
            return Some(running);
        }
        if began.elapsed() > WAIT_AT_MOST {
            return None;
        }
        std::thread::sleep(WAIT_STEP);
    }
}

/// Separates the track into the store, keeps it as one that made its own
/// stems, and brings the stem bank in line, which has the stem player join
/// the link when these are its first stems.
fn turn(state: &AppState, program: &Path, library: u64, id: u64, file: &Path, running: &Running) -> Turn {
    let cancelled = || running.cancelled();
    let mut ready = false;
    let mut why = None;
    let ended = ask_how(program, &json!({ "store": [file] }), true, &cancelled, &mut |_, event| match event.state.as_str() {
        "start" => {}
        "ready" | "done" => ready = true,
        _ => why = Some(explain(&event.reason, &event.detail)),
    });
    match ended {
        Ok(Some(_)) => {}
        Ok(None) => return Turn::Stopped,
        Err(error) => return Turn::Left(error.full_message(), true),
    }
    if !ready {
        let (why, trouble) = why.unwrap_or_else(|| ("the stem maker could not do it".to_owned(), true));
        return Turn::Left(why, trouble);
    }
    if let Err(error) = change_own(state, library, |own| own.made.insert(id)) {
        return Turn::Left(error.full_message(), true);
    }
    match write_link_bank(state, program, Some(&BTreeSet::from([id])), &cancelled, &mut |_, _| {}) {
        Ok(Some(report)) if report.stopped => Turn::Stopped,
        Ok(Some(report)) if report.ready > 0 => Turn::Made,
        Ok(Some(report)) => {
            let first = report.problems.first().map(|problem| explain(&problem.reason, &problem.detail));
            match (report.error, first) {
                (Some(error), _) => Turn::Left(error, true),
                (None, Some((why, trouble))) => Turn::Left(why, trouble),
                (None, None) => Turn::Left("the stem maker could not do it".to_owned(), true),
            }
        }
        Ok(None) => Turn::Left("stems over LINK are turned off".to_owned(), false),
        Err(error) => Turn::Left(error.full_message(), true),
    }
}

/// What the stem maker's reason comes to in words, and whether it is trouble.
fn explain(reason: &str, detail: &str) -> (String, bool) {
    let (why, trouble) = match reason {
        "rate" => ("not 44.1 kHz", false),
        "format" => ("not MP3, WAV, AIFF or FLAC", false),
        "length" => ("over 50 minutes", false),
        "missing" => ("file missing", true),
        "space" => ("no room left on the disk", true),
        _ => {
            let said = detail.lines().next().unwrap_or_default().trim();
            return (if said.is_empty() { "the stem maker could not do it" } else { said }.to_owned(), true);
        }
    };
    (why.to_owned(), trouble)
}

fn tell(events: &LibraryEvents, text: &str, failed: bool) {
    events(EVENT, json!({ "text": text, "failed": failed }));
}

#[cfg(test)]
mod tests {
    use super::{explain, line_up};

    #[test]
    fn the_track_loaded_last_is_made_first_and_waits_once() {
        let mut waiting = std::collections::VecDeque::new();
        for (track, first) in [(1, false), (2, false), (1, false), (3, true), (2, true)] {
            line_up(&mut waiting, track, first);
        }
        assert_eq!(waiting, [2, 3, 1]);
    }

    #[test]
    fn a_track_that_cannot_have_stems_is_not_trouble() {
        assert_eq!(explain("rate", ""), ("not 44.1 kHz".to_owned(), false));
        assert_eq!(explain("length", "7200 s"), ("over 50 minutes".to_owned(), false));
        assert_eq!(explain("format", ""), ("not MP3, WAV, AIFF or FLAC".to_owned(), false));
    }

    #[test]
    fn a_track_whose_stems_failed_is_trouble_and_is_tried_again() {
        assert_eq!(explain("space", ""), ("no room left on the disk".to_owned(), true));
        assert_eq!(explain("missing", ""), ("file missing".to_owned(), true));
    }

    #[test]
    fn what_the_stem_maker_says_of_a_failure_is_told_in_its_own_words() {
        assert_eq!(explain("error", "ffprobe: no audio\nmore"), ("ffprobe: no audio".to_owned(), true));
        assert_eq!(explain("error", ""), ("the stem maker could not do it".to_owned(), true));
    }
}
