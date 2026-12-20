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
//!
//! A track that is loaded without stems has them only some 16 s later
//! ([OBS] `stems:auto` times of 4 days of use), too late for a set that moves
//! on at the pace of neuro drum and bass. So when a deck has a track in, the
//! first few of each list the deck would show for it (the doubles, the
//! second doubles, the transitions) get their stems made ahead
//! ([`ahead`]): the track the DJ picks from a list is then one that has them
//! already. They wait behind every track a deck is waiting for.
//! `RBXPORT_STEMS_AHEAD=n` says how many of each list (`0` for none).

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
/// How many tracks of each list a deck has are made ahead; `0` makes none.
const AHEAD_ENV: &str = "RBXPORT_STEMS_AHEAD";
/// What it is unless it is set. The DJ looks at the top of a list; a long one is made for
/// nothing, while a deck's turn at the stem maker is a quarter of a minute.
const AHEAD_DEFAULT: usize = 3;
/// The most it can be set to.
const AHEAD_MOST: usize = 10;
/// What the window hears about them, as `{ "text": …, "failed": … }`.
pub const EVENT: &str = "stems:auto";
/// How often a track looks whether the run in its way has ended.
const WAIT_STEP: Duration = Duration::from_secs(2);
/// How long it waits for that: a long Generate Stems is no reason to give up.
const WAIT_AT_MOST: Duration = Duration::from_secs(3 * 60 * 60);
/// How many turns a track gets when runs someone asks for keep taking over.
const TURNS: u32 = 4;
/// How many tracks wait to be made ahead, the newest candidates first: a set that moves on leaves the old ones behind.
const LATER_MOST: usize = 24;
/// How many tracks wait for their lists to be looked at, the newest first.
const SEEDS_MOST: usize = 8;
/// How long the lists of a track are let be after they were looked at, and how many such tracks are remembered.
const LOOK_AGAIN_AFTER: Duration = Duration::from_secs(10 * 60);
const LOOKED_MOST: usize = 64;

struct Queue {
    /// Loaded or played, and not looked at yet.
    waiting: VecDeque<u32>,
    /// Candidates from the lists of a deck's track, made when `waiting` is
    /// empty: nobody waits for these yet.
    later: VecDeque<u32>,
    /// Tracks whose stems were started in this run of the application, so a
    /// track that has them, or cannot have them, is not looked at at every
    /// load. One that failed for another reason is not in it: its next load
    /// tries again.
    started: BTreeSet<u32>,
    /// A thread is going through `waiting` and `later`.
    working: bool,
    /// Tracks a deck has in, whose lists are yet to be looked at.
    seeds: VecDeque<u32>,
    /// Tracks whose lists were looked at, and when, the newest last.
    looked: VecDeque<(u32, Instant)>,
    /// A thread is going through `seeds`.
    looking: bool,
}

static QUEUE: Mutex<Queue> = Mutex::new(Queue {
    waiting: VecDeque::new(),
    later: VecDeque::new(),
    started: BTreeSet::new(),
    working: false,
    seeds: VecDeque::new(),
    looked: VecDeque::new(),
    looking: false,
});

impl Queue {
    /// The track to make next, and whether it is one made ahead: a track a
    /// deck has had or played comes before any made ahead.
    fn next(&mut self) -> Option<(u32, bool)> {
        self.waiting.pop_front().map(|track| (track, false)).or_else(|| self.later.pop_front().map(|track| (track, true)))
    }

    /// Takes a track whose lists are to be looked at, the newest ahead of the
    /// others; `false` when they were looked at lately or are waiting for it.
    fn want_lists_of(&mut self, seed: u32, now: Instant) -> bool {
        let lately = self.looked.iter().any(|(looked, at)| *looked == seed && now.saturating_duration_since(*at) < LOOK_AGAIN_AFTER);
        if lately || self.seeds.contains(&seed) {
            return false;
        }
        self.seeds.push_front(seed);
        self.seeds.truncate(SEEDS_MOST);
        true
    }

    /// Takes the next track whose lists are to be looked at, noting the time.
    fn take_seed(&mut self, now: Instant) -> Option<u32> {
        let seed = self.seeds.pop_front()?;
        self.looked.retain(|(looked, _)| *looked != seed);
        self.looked.push_back((seed, now));
        while self.looked.len() > LOOKED_MOST {
            self.looked.pop_front();
        }
        Some(seed)
    }

    /// Takes candidates, in their order, ahead of those that wait already: the
    /// deck that was loaded last is the one whose list is about to be opened.
    /// A track that is being made, was made, waits for a deck or waits already
    /// is not taken twice.
    fn file_later(&mut self, candidates: &[u32]) {
        let mut fresh: Vec<u32> = Vec::new();
        for &track in candidates {
            if !fresh.contains(&track) && !self.started.contains(&track) && !self.waiting.contains(&track) && !self.later.contains(&track) {
                fresh.push(track);
            }
        }
        for track in fresh.into_iter().rev() {
            self.later.push_front(track);
        }
        self.later.truncate(LATER_MOST);
    }
}

fn switched_off() -> bool {
    std::env::var(ENV).is_ok_and(|value| matches!(value.trim(), "0" | "off" | "false" | "no"))
}

/// How many tracks of each list are made ahead.
fn ahead_count() -> usize {
    ahead_count_of(std::env::var(AHEAD_ENV).ok().as_deref())
}

fn ahead_count_of(setting: Option<&str>) -> usize {
    match setting.map(str::trim) {
        Some("off" | "false" | "no") => 0,
        Some(value) => value.parse::<usize>().map_or(AHEAD_DEFAULT, |count| count.min(AHEAD_MOST)),
        None => AHEAD_DEFAULT,
    }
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
    let start = {
        let mut queue = QUEUE.lock();
        if queue.started.contains(&track) {
            return;
        }
        // A deck has it now: it is no longer one to make ahead.
        queue.later.retain(|id| *id != track);
        line_up(&mut queue.waiting, track, first);
        !std::mem::replace(&mut queue.working, true)
    };
    if start {
        start_worker(state, events);
    }
}

/// Starts the thread that goes through `waiting` and `later`. `working` is set by the caller.
fn start_worker(state: &Arc<AppState>, events: LibraryEvents) {
    let state = Arc::clone(state);
    let thread = std::thread::Builder::new().name("auto-stems".to_owned()).spawn(move || work(&state, &events));
    if let Err(error) = thread {
        tracing::warn!(%error, "stems that make themselves could not start");
        QUEUE.lock().working = false;
    }
}

/// A deck has `seed` in. The first few tracks of each list the deck would show for it (the doubles, the second doubles,
/// the transitions) get their stems made, behind every track a deck is waiting for, so that the one the DJ picks from a
/// list has them when it is loaded. Like [`loaded`] it only takes a note and has a thread do the rest: asking the searcher
/// for the lists takes seconds.
pub fn ahead(state: &Arc<AppState>, events: LibraryEvents, seed: u32) {
    let wanted = ahead_count();
    if wanted == 0 || switched_off() {
        return;
    }
    {
        let mut queue = QUEUE.lock();
        if !queue.want_lists_of(seed, Instant::now()) || std::mem::replace(&mut queue.looking, true) {
            return;
        }
    }
    let state = Arc::clone(state);
    let thread = std::thread::Builder::new().name("auto-stems-ahead".to_owned()).spawn(move || look(&state, &events, wanted));
    if let Err(error) = thread {
        tracing::warn!(%error, "stems made ahead could not start");
        QUEUE.lock().looking = false;
    }
}

/// Goes through the tracks whose lists are to be looked at, and files what the lists hold that has no stems.
fn look(state: &Arc<AppState>, events: &LibraryEvents, wanted: usize) {
    loop {
        let seed = {
            let mut queue = QUEUE.lock();
            let seed = queue.take_seed(Instant::now());
            if seed.is_none() {
                queue.looking = false;
            }
            seed
        };
        let Some(seed) = seed else { return };
        // The searcher's trouble must not stop the ones behind it.
        let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| candidates(state, seed, wanted))).unwrap_or_default();
        if found.is_empty() {
            continue;
        }
        tracing::debug!(seed, candidates = found.len(), "tracks of a deck's lists have no stems: making them ahead");
        let start = {
            let mut queue = QUEUE.lock();
            queue.file_later(&found);
            !queue.later.is_empty() && !std::mem::replace(&mut queue.working, true)
        };
        if start {
            start_worker(state, Arc::clone(events));
        }
    }
}

/// The first `wanted` tracks of each list a deck would show for `seed`, one list after the other rank by rank, without
/// those that have stems or are let be. None when the searcher is not there to ask.
fn candidates(state: &AppState, seed: u32, wanted: usize) -> Vec<u32> {
    use crate::double_partners::{listening, partner_ids, Kind};
    if !listening() {
        return Vec::new();
    }
    let (Ok(library), Ok(id)) = (state.library(), library_id(state)) else { return Vec::new() };
    let settings = *state.double_settings.lock();
    let mut lists = vec![partner_ids(&library, seed, Kind::Double, settings)];
    if settings.two {
        lists.push(partner_ids(&library, seed, Kind::Double, settings.second()));
    }
    lists.push(partner_ids(&library, seed, Kind::Transition, settings));
    let mut found = interleave(&lists, wanted, seed);
    found.retain(|track| !settled(state, id, u64::from(*track)));
    found
}

/// The first `wanted` of each list, the lists taking turns, and no track twice or the one the lists are of.
fn interleave(lists: &[Vec<u32>], wanted: usize, seed: u32) -> Vec<u32> {
    let mut found = Vec::new();
    for rank in 0..wanted {
        for list in lists {
            if let Some(&track) = list.get(rank).filter(|track| **track != seed && !found.contains(*track)) {
                found.push(track);
            }
        }
    }
    found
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
            let next = queue.next();
            if next.is_none() {
                queue.working = false;
            }
            next
        };
        let Some((track, ahead)) = next else { return };
        // One track's trouble must not stop the ones behind it.
        let turn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| make(state, events, track, ahead)));
        if turn.is_err() {
            tracing::error!(track, "stems that make themselves failed on a track");
            QUEUE.lock().started.remove(&track);
        }
    }
}

/// Whether a track a deck has had or played waits for its turn.
fn deck_waits() -> bool {
    !QUEUE.lock().waiting.is_empty()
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

/// Makes the stems of one track. `ahead`: no deck has it yet, it is one of a deck's lists, so a track a deck waits for
/// comes before it, and it is not worth the window's red.
fn make(state: &AppState, events: &LibraryEvents, number: u32, ahead: bool) {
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
    if ahead {
        tracing::info!(track = id, %title, "a track of a deck's lists has no stems; making them ahead");
    } else {
        tracing::info!(track = id, %title, "a track without stems was loaded or played; making them");
    }
    let (making, ready, none) = if ahead { ("Making stems ahead for", "Stems ready ahead for", "No stems ahead for") } else { ("Making stems for", "Stems ready for", "No stems for") };
    for _ in 0..TURNS {
        // A deck that waits for a track has it before this one is begun, and again whenever this one is waiting for its turn.
        if ahead && deck_waits() {
            break;
        }
        let Some(running) = wait_for_turn(ahead) else { break };
        tell(events, &format!("{making} \"{title}\""), false);
        match turn(state, &program, library, id, &file, &running) {
            Turn::Made => {
                tracing::info!(track = id, %title, ahead, "stems made for a loaded or played track");
                tell(events, &format!("{ready} \"{title}\""), false);
                return;
            }
            Turn::Left(why, trouble) => {
                tracing::info!(track = id, %title, %why, ahead, "no stems for a loaded or played track");
                if trouble {
                    // What was wrong may be mended by its next load. A track that
                    // cannot have stems is not asked again, as nothing changes that.
                    QUEUE.lock().started.remove(&number);
                }
                // One nobody has loaded is not told as a failure: the DJ was not waiting for it.
                tell(events, &format!("{none} \"{title}\": {why}"), trouble && !ahead);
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
    // Not made this time; its next load asks again. One made ahead goes back to the front of those waiting when a deck
    // has taken its place, and is let go of otherwise: the lists it is in are looked at again in good time.
    let mut queue = QUEUE.lock();
    queue.started.remove(&number);
    if ahead && !queue.waiting.is_empty() {
        queue.later.push_front(number);
    }
}

/// The turn: waits for the run in the way, if any, and has the run for itself. A track made `ahead` gives the turn up for a
/// track a deck waits for, which then has it.
fn wait_for_turn(ahead: bool) -> Option<Running> {
    let began = Instant::now();
    loop {
        if let Some(running) = Running::begin_unasked() {
            return Some(running);
        }
        if began.elapsed() > WAIT_AT_MOST || (ahead && deck_waits()) {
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
    use std::collections::{BTreeSet, VecDeque};
    use std::time::{Duration, Instant};

    use super::{ahead_count_of, explain, interleave, line_up, Queue, AHEAD_DEFAULT, AHEAD_MOST, LATER_MOST, LOOKED_MOST, LOOK_AGAIN_AFTER, SEEDS_MOST};

    fn queue() -> Queue {
        Queue {
            waiting: VecDeque::new(),
            later: VecDeque::new(),
            started: BTreeSet::new(),
            working: false,
            seeds: VecDeque::new(),
            looked: VecDeque::new(),
            looking: false,
        }
    }

    #[test]
    fn the_track_loaded_last_is_made_first_and_waits_once() {
        let mut waiting = std::collections::VecDeque::new();
        for (track, first) in [(1, false), (2, false), (1, false), (3, true), (2, true)] {
            line_up(&mut waiting, track, first);
        }
        assert_eq!(waiting, [2, 3, 1]);
    }

    #[test]
    fn a_track_a_deck_waits_for_is_made_before_any_made_ahead() {
        let mut queue = queue();
        queue.file_later(&[10, 11]);
        line_up(&mut queue.waiting, 5, true);
        assert_eq!(queue.next(), Some((5, false)));
        assert_eq!(queue.next(), Some((10, true)), "the ones made ahead go on when no deck waits");
        assert_eq!(queue.next(), Some((11, true)));
        assert_eq!(queue.next(), None);
    }

    #[test]
    fn the_lists_of_the_deck_loaded_last_are_made_first_and_no_track_waits_twice() {
        let mut queue = queue();
        queue.file_later(&[1, 2, 3]);
        queue.file_later(&[4, 2, 5, 4]);
        assert_eq!(queue.later, [4, 5, 1, 2, 3], "the newer deck's candidates ahead, in their own order, the repeated 2 where it was");
        // A track that was started, or a deck waits for, is not taken.
        queue.started.insert(7);
        queue.waiting.push_back(8);
        queue.file_later(&[7, 8, 9]);
        assert_eq!(queue.later, [9, 4, 5, 1, 2, 3]);
    }

    #[test]
    fn what_waits_to_be_made_ahead_is_limited_and_the_newest_stay() {
        let mut queue = queue();
        for start in 0..4 {
            let batch: Vec<u32> = (0..10).map(|n| start * 100 + n).collect();
            queue.file_later(&batch);
        }
        assert_eq!(queue.later.len(), LATER_MOST);
        assert_eq!(queue.later.front(), Some(&300), "the last deck's first candidate leads");
        assert!(!queue.later.contains(&0), "the oldest candidates are the ones left behind");
    }

    #[test]
    fn the_lists_of_a_track_are_looked_at_once_in_a_while() {
        let mut queue = queue();
        let now = Instant::now();
        assert!(queue.want_lists_of(1, now));
        assert!(!queue.want_lists_of(1, now), "it waits for its look already");
        assert!(queue.want_lists_of(2, now));
        assert_eq!(queue.take_seed(now), Some(2), "the newest first");
        assert!(!queue.want_lists_of(2, now + Duration::from_secs(60)), "looked at a minute ago");
        assert_eq!(queue.take_seed(now), Some(1));
        assert_eq!(queue.take_seed(now), None);
        assert!(queue.want_lists_of(2, now + LOOK_AGAIN_AFTER + Duration::from_secs(1)), "and again when the lists may have changed");
    }

    #[test]
    fn only_so_many_tracks_wait_for_their_lists_and_so_many_are_remembered() {
        let mut queue = queue();
        let now = Instant::now();
        for seed in 0..20 {
            assert!(queue.want_lists_of(seed, now));
        }
        assert_eq!(queue.seeds.len(), SEEDS_MOST);
        assert_eq!(queue.seeds.front(), Some(&19), "the newest are kept");
        #[allow(clippy::cast_possible_truncation)]      // 64 + 10: far from the edge of a u32
        let seeds = 0..LOOKED_MOST as u32 + 10;
        for seed in seeds {
            queue.seeds.push_front(seed);
            queue.take_seed(now);
        }
        assert_eq!(queue.looked.len(), LOOKED_MOST);
    }

    #[test]
    fn the_lists_take_turns_and_no_track_comes_twice() {
        let doubles = vec![1, 2, 3, 4];
        let second = vec![2, 5, 6, 7];
        let transitions = vec![9, 1, 8, 10];
        assert_eq!(interleave(&[doubles.clone(), second.clone(), transitions.clone()], 3, 99), [1, 2, 9, 5, 3, 6, 8]);
        // The track the lists are of is not one of its own candidates; a list that is short only runs out.
        assert_eq!(interleave(&[vec![99, 1], vec![]], 5, 99), [1]);
        assert_eq!(interleave(&[doubles, second, transitions], 0, 99), Vec::<u32>::new());
    }

    #[test]
    fn how_many_are_made_ahead_is_set_and_limited() {
        assert_eq!(ahead_count_of(None), AHEAD_DEFAULT);
        assert_eq!(ahead_count_of(Some("5")), 5);
        assert_eq!(ahead_count_of(Some(" 2 ")), 2);
        assert_eq!(ahead_count_of(Some("0")), 0, "none at all");
        assert_eq!(ahead_count_of(Some("off")), 0);
        assert_eq!(ahead_count_of(Some("500")), AHEAD_MOST);
        assert_eq!(ahead_count_of(Some("many")), AHEAD_DEFAULT, "what is not a number is the default");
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
