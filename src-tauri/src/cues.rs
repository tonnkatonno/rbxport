//! Cue editing: adding, moving and deleting memory cues, hot cues and loops.
//!
//! The four commands here are the only way a cue reaches the writer. They are
//! shaped like the `set_track_*` edits in `commands.rs` — opened per action,
//! refused while rekordbox holds the database, backed up before the first
//! write — with one difference in what happens after: a cue edit changes one
//! track's cues and nothing else, so only that track's rows are re-read
//! (0.6 ms on the reference library [OBS]) and `cues:changed` names the
//! track, rather than reloading the library and dropping every cached page.
//!
//! What the writer does with each column is settled in `rbl-db/src/write.rs`;
//! nothing here chooses a value.
//!
//! Each command is one entry in the library history (#504): the cue rows it
//! changed, read before and after it under the edit gate, so Edit › Undo
//! puts back exactly those rows and nothing else on the track. A Convert
//! Memory Cues to Hot Cues is one entry for the whole track.

use std::sync::Arc;

use rbl_index::Cue;
use serde::Deserialize;
use tauri::State;

use rbl_db::write::CueRevision;

use crate::commands::{announce_history, blocking, write_error};
use crate::error::{AppError, AppResult, ErrorKind};
use crate::state::{AppState, LibraryEdit};

/// Which slot a new cue goes in: `"memory"`, or `{ "hot": "A" }`.
///
/// Read from the wire as one or the other rather than a tagged enum, so the
/// frontend spells a memory cue as the one word rekordbox uses for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CueKind {
    Memory,
    /// A hot cue, by its letter `A` to `P`.
    Hot(char),
}

impl CueKind {
    /// The `djmdCue.Kind` this is stored as, or a refusal naming the letter.
    fn number(&self) -> AppResult<u8> {
        match self {
            Self::Memory => Ok(Cue::MEMORY),
            Self::Hot(letter) => Cue::kind_of_letter(*letter).ok_or_else(|| {
                AppError::new(ErrorKind::Malformed, format!("{letter:?} is not a hot cue slot rekordbox has"))
            }),
        }
    }
}

impl<'de> Deserialize<'de> for CueKind {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Wire {
            Word(String),
            Hot { hot: String },
        }
        match Wire::deserialize(deserializer)? {
            Wire::Word(word) if word == "memory" => Ok(Self::Memory),
            Wire::Word(word) => Err(serde::de::Error::custom(format!(
                "{word:?} is not a cue kind; use \"memory\" or {{ \"hot\": \"A\" }}"
            ))),
            Wire::Hot { hot } => {
                let mut letters = hot.chars();
                match (letters.next(), letters.next()) {
                    (Some(letter), None) => Ok(Self::Hot(letter)),
                    _ => Err(serde::de::Error::custom(format!("{hot:?} is not one hot cue letter"))),
                }
            }
        }
    }
}

/// One cue edit, as the writer applies it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CueEdit {
    Add { track: String, kind: CueKind, position_ms: u32 },
    /// `beat_loop` is the Auto Beat Loop length as numerator and
    /// denominator, `(4, 1)` or `(1, 2)`; `None` when only In and Out are known.
    AddLoop { track: String, kind: CueKind, in_ms: u32, out_ms: u32, beat_loop: Option<(u16, u16)> },
    Move { cue: String, position_ms: u32 },
    /// A hot cue to another pad slot, the cues between the two shifting over.
    Slot { cue: String, kind: CueKind },
    /// Fork: a hot cue onto a FREE pad slot, no other cue moving (the local API's rearrangement).
    Place { cue: String, kind: CueKind },
    Colour { cue: String, colour: Option<u8> },
    Comment { cue: String, comment: String },
    /// A memory loop set as, or cleared from being, its track's Active Loop.
    ActiveLoop { cue: String, on: bool },
    Delete { cue: String },
}

/// What an edit did: the cue it touched and the track whose cues to re-read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CueChange {
    pub track: String,
    pub cue: String,
}

/// Applies one edit through an open writer.
///
/// Apart from the commands so it can be tested against a fixture in a tempdir
/// without a Tauri app: everything the commands add around this is the
/// blocking thread and the reload.
pub fn apply(writer: &mut rbl_db::write::Writer, edit: CueEdit) -> AppResult<CueChange> {
    match edit {
        CueEdit::Add { track, kind, position_ms } => {
            let cue = writer.add_cue(&track, kind.number()?, position_ms).map_err(write_error)?;
            Ok(CueChange { track, cue })
        }
        CueEdit::AddLoop { track, kind, in_ms, out_ms, beat_loop } => {
            let cue = writer
                .add_beat_loop(&track, kind.number()?, in_ms, out_ms, beat_loop)
                .map_err(write_error)?;
            Ok(CueChange { track, cue })
        }
        CueEdit::Move { cue, position_ms } => {
            let track = owner_of(writer, &cue)?;
            let changed = writer.move_cue(&cue, position_ms).map_err(write_error)?;
            if changed.rows == 0 {
                return Err(AppError::new(ErrorKind::NotFound, format!("no cue {cue}")));
            }
            Ok(CueChange { track, cue })
        }
        CueEdit::Slot { cue, kind } => {
            let track = owner_of(writer, &cue)?;
            let changed = writer.move_hot_cue(&cue, kind.number()?).map_err(write_error)?;
            if changed.rows == 0 {
                return Err(AppError::new(ErrorKind::NotFound, format!("no cue {cue}")));
            }
            Ok(CueChange { track, cue })
        }
        CueEdit::Place { cue, kind } => {
            let track = owner_of(writer, &cue)?;
            let changed = writer.place_hot_cue(&cue, kind.number()?).map_err(write_error)?;
            if changed.rows == 0 {
                return Err(AppError::new(ErrorKind::NotFound, format!("no cue {cue}")));
            }
            Ok(CueChange { track, cue })
        }
        CueEdit::Colour { cue, colour } => {
            let track = owner_of(writer, &cue)?;
            let changed = writer.set_cue_colour(&cue, colour).map_err(write_error)?;
            if changed.rows == 0 {
                return Err(AppError::new(ErrorKind::NotFound, format!("no cue {cue}")));
            }
            Ok(CueChange { track, cue })
        }
        CueEdit::Comment { cue, comment } => {
            let track = owner_of(writer, &cue)?;
            let changed = writer.set_cue_comment(&cue, &comment).map_err(write_error)?;
            if changed.rows == 0 {
                return Err(AppError::new(ErrorKind::NotFound, format!("no cue {cue}")));
            }
            Ok(CueChange { track, cue })
        }
        CueEdit::ActiveLoop { cue, on } => {
            let track = owner_of(writer, &cue)?;
            // No rows is an Active Loop already set, or one not set being
            // cleared: the cue is there, so that is not a missing cue.
            writer.set_active_loop(&cue, on).map_err(write_error)?;
            Ok(CueChange { track, cue })
        }
        CueEdit::Delete { cue } => {
            // Looked up before the delete: a deleted cue no longer reports an
            // owner, and the owner is whose cues the index has to re-read.
            let track = owner_of(writer, &cue)?;
            let changed = writer.delete_cue(&cue).map_err(write_error)?;
            if changed.rows == 0 {
                return Err(AppError::new(ErrorKind::NotFound, format!("no cue {cue}")));
            }
            Ok(CueChange { track, cue })
        }
    }
}

impl CueEdit {
    /// What Edit › Undo calls this edit: rekordbox's own name for the
    /// control that makes it where there is one (`Set Memory Cue`,
    /// `Set Hot Cue`), else what it does.
    fn label(&self) -> &'static str {
        match self {
            Self::Add { kind: CueKind::Memory, .. } => "Set Memory Cue",
            Self::Add { kind: CueKind::Hot(_), .. } => "Set Hot Cue",
            Self::AddLoop { .. } => "Set Loop",
            Self::Move { .. } => "Move Cue",
            Self::Slot { .. } | Self::Place { .. } => "Move Hot Cue",
            Self::Colour { .. } => "Cue Color",
            Self::Comment { .. } => "Cue Comment",
            Self::ActiveLoop { .. } => "Active Loop",
            Self::Delete { .. } => "Delete Cue",
        }
    }
}

/// [`apply`], with the rows it changed: the track's cue rows read before
/// and after through the same writer, which the caller holds under the edit
/// gate, so nothing else's change is mistaken for this edit's.
pub fn apply_recorded(writer: &mut rbl_db::write::Writer, edit: CueEdit) -> AppResult<(CueChange, CueRevision)> {
    let track = match &edit {
        CueEdit::Add { track, .. } | CueEdit::AddLoop { track, .. } => track.clone(),
        CueEdit::Move { cue, .. }
        | CueEdit::Slot { cue, .. }
        | CueEdit::Place { cue, .. }
        | CueEdit::Colour { cue, .. }
        | CueEdit::Comment { cue, .. }
        | CueEdit::ActiveLoop { cue, .. }
        | CueEdit::Delete { cue } => owner_of(writer, cue)?,
    };
    let before = writer.cue_rows(&track).map_err(write_error)?;
    let change = apply(writer, edit)?;
    let after = writer.cue_rows(&change.track).map_err(write_error)?;
    let revision = CueRevision::between(&change.track, &before, &after);
    Ok((change, revision))
}

fn owner_of(writer: &rbl_db::write::Writer, cue: &str) -> AppResult<String> {
    writer
        .cue_owner(cue)
        .map_err(write_error)?
        .ok_or_else(|| AppError::new(ErrorKind::NotFound, format!("no cue {cue}")))
}

/// Where an edit's history goes: its own entry, or folded into a
/// conversion's, which records the whole track's as one at the end.
enum Record {
    Entry,
    Into(Arc<parking_lot::Mutex<Option<CueRevision>>>),
}

/// Opens the writer, applies one edit, records it, re-reads that track's
/// cues, and tells the interface which track changed.
async fn edit_cues<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: State<'_, Arc<AppState>>,
    name: &'static str,
    edit: CueEdit,
    record: Record,
) -> AppResult<CueChange> {
    let writing = Arc::clone(&state);
    let label = edit.label();
    let recorded = matches!(record, Record::Entry);
    let change = blocking(name, move || {
        let state = writing;
        // Held from the write until the entry is recorded, so no Undo runs
        // in between and finds rows the history does not know of yet.
        let _gate = state.edit_gate.lock();
        // `apply` answers with the interface's error; the writer's own
        // refusals are carried out of the closure and mapped the same way.
        // The history-owning write: this edit records itself, so it is not
        // a write outside the history that ends the Redo branch on its own.
        let (change, revision) = match state.write_history_then(|writer| Ok(apply_recorded(writer, edit)), |_, applied| Ok(applied)) {
            Ok(applied) => applied?,
            Err(refused) => return Err(write_error(refused)),
        };
        match record {
            Record::Entry if !revision.is_empty() => state.edit_history.lock().record(LibraryEdit::Cues(revision), label),
            Record::Entry => {}
            Record::Into(whole) => match &mut *whole.lock() {
                Some(earlier) => earlier.extend(revision),
                slot @ None => *slot = Some(revision),
            },
        }
        // The writer held the file read-write; `write` has closed it before
        // the read-only handle below opens, as an edit in `commands.rs` is.
        let db = state.open_read_only().map_err(write_error)?;
        // The library that is published now: a write that ended while this one waited published a copy.
        let library = state.library()?;
        rbl_index::reload_cues_of(&db, &library, &change.track)
            .map_err(|e| AppError::new(ErrorKind::Internal, e.to_string()))?;
        Ok(change)
    })
    .await?;
    // The track's id, well inside the 1 KB event cap. Every deck showing the
    // track refetches its cues; nothing else has anything to do.
    let _ = tauri::Emitter::emit(&app, "cues:changed", &change.track);
    if recorded {
        announce_history(&app, &state);
    }
    Ok(change)
}

/// What [`add_hot_cues`] did with each cue it was asked for.
#[derive(Debug, Clone, serde::Serialize)]
pub struct HotCueOutcome {
    /// The letter, the position in ms and the new cue's id.
    pub added: Vec<(char, u32, String)>,
    /// The letter and why it was left.
    pub skipped: Vec<(char, &'static str)>,
}

/// Adds hot cues to a track by letter, for the local API. A slot that is already taken (or asked for twice) is left as it is:
/// this never replaces a cue. Each goes through the same edit as the interface Add Cue, so the index refreshes and a deck
/// showing the track redraws.
pub(crate) async fn add_hot_cues<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    track: String,
    wanted: Vec<(char, u32)>,
) -> AppResult<HotCueOutcome> {
    use tauri::Manager as _;
    let library = app.state::<Arc<AppState>>().library()?;
    let Some(row) = library.row_of(&track) else {
        return Err(AppError::new(ErrorKind::NotFound, "That track is not in the library."));
    };
    let mut taken: std::collections::HashSet<char> = library.cues_of(row).iter().filter_map(Cue::hot_letter).collect();
    let mut outcome = HotCueOutcome { added: Vec::new(), skipped: Vec::new() };
    for (letter, position_ms) in wanted {
        let letter = letter.to_ascii_uppercase();
        if !taken.insert(letter) {
            outcome.skipped.push((letter, "occupied"));
            continue;
        }
        let edit = CueEdit::Add { track: track.clone(), kind: CueKind::Hot(letter), position_ms };
        let id = edit_cues(app.clone(), app.state::<Arc<AppState>>(), "add_hot_cue", edit, Record::Entry).await?.cue;
        outcome.added.push((letter, position_ms, id));
    }
    Ok(outcome)
}

/// One track's hot cues to add in a batch, for the local API: letters with positions in milliseconds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotCuePlan {
    pub track: String,
    pub cues: Vec<(char, u32)>,
}

/// The letters a batch left out, each with the reason.
type Skipped = Vec<(char, String)>;

/// What a batch did on one track: the cues added (letter, position in ms, new cue id) and the letters left out.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct HotCueBatchOutcome {
    pub track: String,
    pub added: Vec<(char, u32, String)>,
    pub skipped: Skipped,
}

/// Which of a track's wanted cues can go in: a letter already in `taken` (a cue on the track, or the same letter asked for earlier
/// in the batch) is left out and reported, and the letters that go in are added to `taken`. Nothing is ever replaced.
fn plan_additions(taken: &mut std::collections::HashSet<char>, wanted: &[(char, u32)]) -> (Vec<(char, u32)>, Skipped) {
    let (mut todo, mut skipped) = (Vec::new(), Vec::new());
    for &(letter, position_ms) in wanted {
        let letter = letter.to_ascii_uppercase();
        if taken.insert(letter) {
            todo.push((letter, position_ms));
        } else {
            skipped.push((letter, "occupied".to_owned()));
        }
    }
    (todo, skipped)
}

type Addition = (usize, Vec<(char, u32, CueEdit)>);

/// Adds hot cues to many tracks in one write, for the local API (a client that cues thousands of tracks would otherwise take hours,
/// one save per cue). Like [`add_hot_cues`] it never replaces a cue: a slot the track already has is skipped and reported. Unlike it,
/// the writes are not entries of the Undo history: a client working in the background must not fill the user's Undo with cues the user
/// did not make (the client's own list of what it added is how they come off again, through [`arrange_hot_cues`]). Afterwards every
/// touched track's cues are re-read and `cues:changed` names it.
pub(crate) async fn add_hot_cues_batch<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    plans: Vec<HotCuePlan>,
) -> AppResult<Vec<HotCueBatchOutcome>> {
    use tauri::Manager as _;
    let state = Arc::clone(&app.state::<Arc<AppState>>());
    let outcomes = blocking("add_hot_cues_batch", move || {
        // The edit gate is held from the planning to the reload below (it is reentrant, so `write` takes it again). A
        // write that ends while this one waits publishes a copy of the library with a cue table of its own; a library
        // taken before that and filled in after it is the old copy, and the cues written here would be missing from the
        // one everybody reads (a deck writing its history in the middle of a batch did that to six tracks).
        let _gate = state.edit_gate.lock();
        let library = state.library()?;
        let mut taken: std::collections::HashMap<String, std::collections::HashSet<char>> = std::collections::HashMap::new();
        let mut outcomes = Vec::with_capacity(plans.len());
        let mut steps: Vec<Addition> = Vec::new();
        for plan in &plans {
            let mut outcome = HotCueBatchOutcome { track: plan.track.clone(), ..HotCueBatchOutcome::default() };
            match library.row_of(&plan.track) {
                None => outcome.skipped.extend(plan.cues.iter().map(|&(letter, _)| (letter.to_ascii_uppercase(), "no such track".to_owned()))),
                Some(row) => {
                    let taken = taken
                        .entry(plan.track.clone())
                        .or_insert_with(|| library.cues_of(row).iter().filter_map(Cue::hot_letter).collect());
                    let (todo, skipped) = plan_additions(taken, &plan.cues);
                    outcome.skipped = skipped;
                    if !todo.is_empty() {
                        let edits = todo
                            .into_iter()
                            .map(|(letter, position_ms)| {
                                (letter, position_ms, CueEdit::Add { track: plan.track.clone(), kind: CueKind::Hot(letter), position_ms })
                            })
                            .collect();
                        steps.push((outcomes.len(), edits));
                    }
                }
            }
            outcomes.push(outcome);
        }
        let touched: Vec<String> = steps.iter().map(|(i, _)| outcomes[*i].track.clone()).collect();
        if steps.is_empty() {
            return Ok(outcomes);
        }
        let results = match state.write(|writer| {
            Ok(steps
                .into_iter()
                .map(|(i, edits)| {
                    (i, edits.into_iter().map(|(letter, position_ms, edit)| (letter, position_ms, apply(writer, edit))).collect::<Vec<_>>())
                })
                .collect::<Vec<_>>())
        }) {
            Ok(results) => results,
            Err(refused) => return Err(write_error(refused)),
        };
        for (i, done) in results {
            for (letter, position_ms, result) in done {
                match result {
                    Ok(change) => outcomes[i].added.push((letter, position_ms, change.cue)),
                    Err(e) => outcomes[i].skipped.push((letter, e.message)),
                }
            }
        }
        let db = state.open_read_only().map_err(write_error)?;
        // The library that is published now, not the one taken before the write.
        let library = state.library()?;
        for track in &touched {
            rbl_index::reload_cues_of(&db, &library, track).map_err(|e| AppError::new(ErrorKind::Internal, e.to_string()))?;
        }
        Ok(outcomes)
    })
    .await?;
    for o in outcomes.iter().filter(|o| !o.added.is_empty()) {
        let _ = tauri::Emitter::emit(&app, "cues:changed", &o.track);
    }
    Ok(outcomes)
}

/// One track's hot cues rearranged, for the local API (fork): the cues at `delete` removed, then each `(from, to)` move made, in
/// order. Letters name the slots as they were before anything happened; a move is made only into a slot that is free by then,
/// so nothing slides and nothing is overwritten.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arrangement {
    pub track: String,
    pub delete: Vec<char>,
    pub moves: Vec<(char, char)>,
}

/// What [`arrange_hot_cues`] did on one track.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct ArrangeOutcome {
    pub track: String,
    pub deleted: Vec<char>,
    pub moved: Vec<(char, char)>,
    pub skipped: Vec<String>,
}

type Step = (CueEdit, Option<char>, Option<(char, char)>);

/// The edits an arrangement needs, worked out from the track's cues before any edit: which cue sits on each letter, and
/// whether each step can be made (a deleted or moved letter has a cue, a move lands on a slot that is free by then).
fn plan_arrangement(cues: &[Cue], plan: &Arrangement) -> (Vec<Step>, Vec<String>) {
    let mut at: std::collections::HashMap<char, u32> =
        cues.iter().filter_map(|c| c.hot_letter().filter(|_| c.id != 0).map(|l| (l, c.id))).collect();
    let (mut edits, mut skipped) = (Vec::new(), Vec::new());
    for &letter in &plan.delete {
        match at.remove(&letter) {
            Some(id) => edits.push((CueEdit::Delete { cue: id.to_string() }, Some(letter), None)),
            None => skipped.push(format!("delete {letter}: no hot cue there")),
        }
    }
    for &(from, to) in &plan.moves {
        if at.contains_key(&to) {
            skipped.push(format!("move {from} to {to}: {to} is taken"));
            continue;
        }
        match at.remove(&from) {
            Some(id) => {
                at.insert(to, id);
                edits.push((CueEdit::Place { cue: id.to_string(), kind: CueKind::Hot(to) }, None, Some((from, to))));
            }
            None => skipped.push(format!("move {from} to {to}: no hot cue at {from}")),
        }
    }
    (edits, skipped)
}

/// Rearranges hot cues on many tracks in one write (the local API's batch: thousands of tracks would take hours one save at a
/// time). Each step is the same writer edit as the interface's delete / move-to-slot; afterwards every touched track's cues are
/// re-read and `cues:changed` names it.
pub(crate) async fn arrange_hot_cues<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    plans: Vec<Arrangement>,
) -> AppResult<Vec<ArrangeOutcome>> {
    use tauri::Manager as _;
    let state = Arc::clone(&app.state::<Arc<AppState>>());
    let outcomes = blocking("arrange_hot_cues", move || {
        // The edit gate is held from the planning to the reload below (it is reentrant, so `write` takes it again). A
        // write that ends while this one waits publishes a copy of the library with a cue table of its own; a library
        // taken before that and filled in after it is the old copy, and the cues written here would be missing from the
        // one everybody reads (a deck writing its history in the middle of a batch did that to six tracks).
        let _gate = state.edit_gate.lock();
        let library = state.library()?;
        let mut outcomes = Vec::with_capacity(plans.len());
        let mut steps: Vec<(usize, Vec<Step>)> = Vec::new();
        for plan in &plans {
            let mut outcome = ArrangeOutcome { track: plan.track.clone(), ..ArrangeOutcome::default() };
            match library.row_of(&plan.track) {
                None => outcome.skipped.push("no such track".to_owned()),
                Some(row) => {
                    let (edits, skipped) = plan_arrangement(&library.cues_of(row), plan);
                    outcome.skipped = skipped;
                    if !edits.is_empty() {
                        steps.push((outcomes.len(), edits));
                    }
                }
            }
            outcomes.push(outcome);
        }
        let touched: Vec<String> = steps.iter().map(|(i, _)| outcomes[*i].track.clone()).collect();
        if steps.is_empty() {
            return Ok(outcomes);
        }
        let results = match state.write(|writer| {
            Ok(steps
                .into_iter()
                .map(|(i, edits)| (i, edits.into_iter().map(|(edit, del, mv)| (apply(writer, edit), del, mv)).collect::<Vec<_>>()))
                .collect::<Vec<_>>())
        }) {
            Ok(results) => results,
            Err(refused) => return Err(write_error(refused)),
        };
        for (i, done) in results {
            for (result, del, mv) in done {
                match result {
                    Ok(_) => {
                        outcomes[i].deleted.extend(del);
                        outcomes[i].moved.extend(mv);
                    }
                    Err(e) => outcomes[i].skipped.push(e.message),
                }
            }
        }
        let db = state.open_read_only().map_err(write_error)?;
        // The library that is published now, not the one taken before the write.
        let library = state.library()?;
        for track in &touched {
            rbl_index::reload_cues_of(&db, &library, track).map_err(|e| AppError::new(ErrorKind::Internal, e.to_string()))?;
        }
        Ok(outcomes)
    })
    .await?;
    for o in outcomes.iter().filter(|o| !o.deleted.is_empty() || !o.moved.is_empty()) {
        let _ = tauri::Emitter::emit(&app, "cues:changed", &o.track);
    }
    Ok(outcomes)
}

#[tauri::command]
pub async fn add_cue<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: State<'_, Arc<AppState>>,
    track: String,
    kind: CueKind,
    position_ms: u32,
) -> AppResult<String> {
    edit_cues(app, state, "add_cue", CueEdit::Add { track, kind, position_ms }, Record::Entry)
        .await
        .map(|change| change.cue)
}

/// Adds a loop: a cue with an out point. `beats` is the loop's length in
/// beats when the caller knows it — a whole number of beats, or one over a
/// whole number for the Auto Beat Loop's 1/2 to 1/64 — and left out when In
/// and Out are all there is, which is what most of the library's loops record.
#[tauri::command]
pub async fn add_loop<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: State<'_, Arc<AppState>>,
    track: String,
    kind: CueKind,
    in_ms: u32,
    out_ms: u32,
    beats: Option<f64>,
) -> AppResult<String> {
    let beat_loop = beats.map(beat_fraction).transpose()?;
    let edit = CueEdit::AddLoop { track, kind, in_ms, out_ms, beat_loop };
    edit_cues(app, state, "add_loop", edit, Record::Entry).await.map(|change| change.cue)
}

/// A beat loop length as rekordbox's `StAutoBeatLoop` holds it: 4 beats is
/// `(4, 1)`, a quarter `(1, 4)`. [OBS static] rekordbox 7.2.19
/// `UiPlayer::getAutoBeatInfo` @0x102259ecc reads a numerator of 1 over 2 to
/// 64, or a whole number of beats over 1; nothing else is a length it sets.
fn beat_fraction(beats: f64) -> AppResult<(u16, u16)> {
    let whole = |value: f64| (value.fract() == 0.0 && (1.0..=f64::from(u16::MAX)).contains(&value)).then_some(value);
    let refused = || AppError::new(ErrorKind::Malformed, format!("{beats} is not a beat loop length rekordbox has"));
    if !beats.is_finite() || beats <= 0.0 {
        return Err(refused());
    }
    if beats >= 1.0 {
        // Checked as whole and in range just above, so the cast is exact.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        return whole(beats).map(|value| (value as u16, 1)).ok_or_else(refused);
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    whole(1.0 / beats).map(|value| (1, value as u16)).ok_or_else(refused)
}

#[tauri::command]
pub async fn move_cue<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: State<'_, Arc<AppState>>,
    cue: String,
    position_ms: u32,
) -> AppResult<()> {
    edit_cues(app, state, "move_cue", CueEdit::Move { cue, position_ms }, Record::Entry).await.map(|_| ())
}

/// Moves a hot cue to another pad slot, shifting the cues between the two by one.
#[tauri::command]
pub async fn move_hot_cue<R: tauri::Runtime>(
    app: tauri::AppHandle<R>, state: State<'_, Arc<AppState>>, cue: String, kind: CueKind,
) -> AppResult<()> {
    edit_cues(app, state, "move_hot_cue", CueEdit::Slot { cue, kind }, Record::Entry).await.map(|_| ())
}

#[tauri::command]
pub async fn set_cue_colour<R: tauri::Runtime>(
    app: tauri::AppHandle<R>, state: State<'_, Arc<AppState>>, cue: String, colour: Option<u8>,
) -> AppResult<()> {
    edit_cues(app, state, "set_cue_colour", CueEdit::Colour { cue, colour }, Record::Entry).await.map(|_| ())
}

#[tauri::command]
pub async fn set_cue_comment<R: tauri::Runtime>(
    app: tauri::AppHandle<R>, state: State<'_, Arc<AppState>>, cue: String, comment: String,
) -> AppResult<()> {
    edit_cues(app, state, "set_cue_comment", CueEdit::Comment { cue, comment }, Record::Entry).await.map(|_| ())
}

/// Sets a memory loop as its track's Active Loop, or clears it: the MEMORY
/// panel's loop button, as rekordbox's is. Setting one clears the track's
/// previous Active Loop.
#[tauri::command]
pub async fn set_active_loop<R: tauri::Runtime>(
    app: tauri::AppHandle<R>, state: State<'_, Arc<AppState>>, cue: String, on: bool,
) -> AppResult<()> {
    edit_cues(app, state, "set_active_loop", CueEdit::ActiveLoop { cue, on }, Record::Entry).await.map(|_| ())
}

#[tauri::command]
pub async fn delete_cue<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: State<'_, Arc<AppState>>,
    cue: String,
) -> AppResult<()> {
    edit_cues(app, state, "delete_cue", CueEdit::Delete { cue }, Record::Entry).await.map(|_| ())
}

/// Convert Memory Cues to Hot Cues: each memory cue of the track, in order
/// of position, becomes a hot cue in the next free slot from A, loops
/// staying loops. The memory cues are kept [ASSUME: whether rekordbox keeps
/// or removes them has not been recorded]. Resolves to how many were made;
/// none when every slot is taken or there is nothing to convert.
#[tauri::command]
pub async fn convert_memory_cues_to_hot<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: State<'_, Arc<AppState>>,
    track: String,
) -> AppResult<u32> {
    let library = state.library()?;
    let Some(row) = library.row_of(&track) else {
        return Err(AppError::new(ErrorKind::NotFound, "That track is not in the library."));
    };
    let cues = library.cues_of(row);
    let plan = conversion_plan(&cues);
    // Each cue is written and announced as it is made; the history gets the
    // whole conversion as one entry once they are, or as far as it got.
    let whole = Arc::new(parking_lot::Mutex::new(None));
    let mut made = 0;
    let mut outcome = Ok(());
    for (kind, position_ms, out_ms) in plan {
        let edit = if out_ms > position_ms {
            CueEdit::AddLoop { track: track.clone(), kind: CueKind::Hot(kind), in_ms: position_ms, out_ms, beat_loop: None }
        } else {
            CueEdit::Add { track: track.clone(), kind: CueKind::Hot(kind), position_ms }
        };
        let record = Record::Into(Arc::clone(&whole));
        if let Err(error) = edit_cues(app.clone(), state.clone(), "convert_memory_cues_to_hot", edit, record).await {
            outcome = Err(error);
            break;
        }
        made += 1;
    }
    let revision = whole.lock().take();
    if let Some(revision) = revision.filter(|revision| !revision.is_empty()) {
        let writing = Arc::clone(&state);
        blocking("convert_memory_cues_to_hot", move || {
            let _gate = writing.edit_gate.lock();
            writing.edit_history.lock().record(LibraryEdit::Cues(revision), "Convert Memory Cues to Hot Cues");
            Ok(())
        })
        .await?;
        announce_history(&app, &state);
    }
    outcome.map(|()| made)
}

/// Which hot cue each memory cue becomes: `(letter, in, out)`, memory cues
/// by position into the free letters in order.
fn conversion_plan(cues: &[Cue]) -> Vec<(char, u32, u32)> {
    let taken: Vec<char> = cues.iter().filter_map(Cue::hot_letter).collect();
    let mut free = ('A'..='P').filter(|letter| !taken.contains(letter));
    let mut memory: Vec<&Cue> = cues.iter().filter(|c| c.is_memory()).collect();
    memory.sort_by_key(|c| c.position_ms);
    memory
        .into_iter()
        .filter_map(|cue| free.next().map(|letter| (letter, cue.position_ms, cue.out_ms)))
        .collect()
}

#[cfg(test)]
mod tests {
    // Every test builds its own library in a tempdir, the way the writer's
    // own tests do. `RBXPORT_TEST` makes the writer refuse the real install
    // as well, and a fixture is never marked as one.
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

    use super::*;
    use rbl_db::fixture::{self, track_id, Shape};
    use rbl_db::write::Writer;
    use rbl_db::{Library as Db, OpenMode};

    struct Fixture {
        _dir: tempfile::TempDir,
        writer: Writer,
        library: rbl_index::Library,
    }

    fn open() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let location = fixture::build(dir.path(), Shape::default()).expect("build the fixture");
        let writer = Writer::open(location.clone(), dir.path().join("backups")).expect("writer");
        let db = Db::open(location, OpenMode::ReadOnly).expect("read-only");
        let (library, _) = rbl_index::load(&db).expect("index");
        Fixture { _dir: dir, writer, library }
    }

    impl Fixture {
        /// What `edit_cues` does after `apply`, without the Tauri app.
        fn reload(&self, track: &str) {
            let db = Db::open(self.writer.library().location().clone(), OpenMode::ReadOnly).unwrap();
            rbl_index::reload_cues_of(&db, &self.library, track).unwrap();
        }

        fn cues(&self, track: &str) -> Vec<Cue> {
            self.library.cues_of(self.library.row_of(track).unwrap())
        }
    }

    #[test]
    fn a_batch_leaves_out_a_taken_letter_and_a_letter_asked_for_twice() {
        let mut taken: std::collections::HashSet<char> = ['A'].into_iter().collect();
        let (todo, skipped) = plan_additions(&mut taken, &[('a', 1), ('b', 2), ('B', 3), ('e', 4)]);
        assert_eq!(todo, [('B', 2), ('E', 4)]);
        assert_eq!(skipped, [('A', "occupied".to_owned()), ('B', "occupied".to_owned())]);
        // Another entry for the same track sees what the first one took.
        let (todo, skipped) = plan_additions(&mut taken, &[('E', 9), ('F', 9)]);
        assert_eq!(todo, [('F', 9)]);
        assert_eq!(skipped, [('E', "occupied".to_owned())]);
    }

    #[test]
    fn an_arrangement_deletes_then_moves_onto_free_slots_only() {
        let mut f = open();
        let track = track_id(0);
        for (letter, ms) in [('A', 300), ('E', 44_000), ('B', 55_000), ('F', 99_000), ('C', 110_000)] {
            apply(&mut f.writer, CueEdit::Add { track: track.clone(), kind: CueKind::Hot(letter), position_ms: ms }).unwrap();
        }
        f.reload(&track);
        // the searcher's layout E-B-F-C (start cue on A) becomes E-A-F-B; the last move lands on a taken slot and is left
        let plan = Arrangement { track: track.clone(), delete: vec!['A'], moves: vec![('B', 'A'), ('C', 'B'), ('F', 'E')] };
        let (steps, skipped) = plan_arrangement(&f.cues(&track), &plan);
        assert_eq!(steps.len(), 3);
        assert_eq!(skipped, vec!["move F to E: E is taken".to_owned()]);
        for (edit, _, _) in steps {
            apply(&mut f.writer, edit).unwrap();
        }
        f.reload(&track);
        let mut got: Vec<(char, u32)> = f.cues(&track).iter().filter_map(|c| c.hot_letter().map(|l| (l, c.position_ms))).collect();
        got.sort_unstable();
        assert_eq!(got, vec![('A', 55_000), ('B', 110_000), ('E', 44_000), ('F', 99_000)]);
    }

    /// A move past other slots (B to G) must not carry the cues it passes: the
    /// pad-drag move slid C–F down one, which put E/F on D/E [OBS 2026-11-16].
    #[test]
    fn an_arrangement_move_past_other_cues_leaves_them_where_they_are() {
        let mut f = open();
        let track = track_id(0);
        for (letter, ms) in [('A', 174), ('B', 22_117), ('C', 44_060), ('D', 109_884), ('E', 33_084), ('F', 98_913)] {
            apply(&mut f.writer, CueEdit::Add { track: track.clone(), kind: CueKind::Hot(letter), position_ms: ms }).unwrap();
        }
        f.reload(&track);
        let plan = Arrangement { track: track.clone(), delete: vec!['A'], moves: vec![('B', 'G'), ('C', 'A'), ('D', 'B')] };
        let (steps, skipped) = plan_arrangement(&f.cues(&track), &plan);
        assert!(skipped.is_empty(), "{skipped:?}");
        for (edit, _, _) in steps {
            apply(&mut f.writer, edit).unwrap();
        }
        f.reload(&track);
        let mut got: Vec<(char, u32)> = f.cues(&track).iter().filter_map(|c| c.hot_letter().map(|l| (l, c.position_ms))).collect();
        got.sort_unstable();
        assert_eq!(got, vec![('A', 44_060), ('B', 109_884), ('E', 33_084), ('F', 98_913), ('G', 22_117)]);
    }

    fn kind(json: &str) -> Result<CueKind, serde_json::Error> {
        serde_json::from_str(json)
    }

    #[test]
    fn the_kind_is_the_word_memory_or_a_hot_cue_letter() {
        assert_eq!(kind("\"memory\"").unwrap(), CueKind::Memory);
        assert_eq!(kind("{\"hot\":\"A\"}").unwrap(), CueKind::Hot('A'));
        assert_eq!(kind("{\"hot\":\"p\"}").unwrap(), CueKind::Hot('p'));
        assert!(kind("\"hot\"").is_err(), "a hot cue needs its letter");
        assert!(kind("{\"hot\":\"AB\"}").is_err());
        assert!(kind("{\"hot\":\"\"}").is_err());
        assert!(kind("3").is_err());
    }

    #[test]
    fn a_beat_loop_length_is_rekordbox_s_numerator_over_denominator() {
        assert_eq!(beat_fraction(4.0).unwrap(), (4, 1));
        assert_eq!(beat_fraction(512.0).unwrap(), (512, 1));
        assert_eq!(beat_fraction(1.0).unwrap(), (1, 1));
        assert_eq!(beat_fraction(0.5).unwrap(), (1, 2));
        assert_eq!(beat_fraction(1.0 / 64.0).unwrap(), (1, 64));
        for odd in [0.0, -4.0, 1.5, 0.3, f64::NAN, f64::INFINITY, 70_000.0] {
            assert_eq!(beat_fraction(odd).unwrap_err().kind, ErrorKind::Malformed, "{odd}");
        }
    }

    #[test]
    fn a_memory_loop_saved_from_an_auto_beat_loop_reloads_as_a_memory_loop() {
        // #411: MEMORY during an Auto Beat Loop of half a beat, then the
        // track's cues re-read as a reload would.
        let mut f = open();
        let track = track_id(1);
        let change = apply(
            &mut f.writer,
            CueEdit::AddLoop {
                track: track.clone(),
                kind: CueKind::Memory,
                in_ms: 20_000,
                out_ms: 20_250,
                beat_loop: Some((1, 2)),
            },
        )
        .unwrap();
        f.reload(&track);
        let cues = f.cues(&track);
        assert_eq!(cues.len(), 1);
        assert!(cues[0].is_memory());
        assert_eq!((cues[0].position_ms, cues[0].out_ms), (20_000, 20_250));
        let size: i64 = f
            .writer
            .library()
            .connection()
            .query_row("SELECT BeatLoopSize FROM djmdCue WHERE ID = ?1", [&change.cue], |r| r.get(0))
            .unwrap();
        assert_eq!(size, (1 << 16) | 2);
    }

    #[test]
    fn the_memory_loop_button_moves_the_active_loop_and_the_index_follows() {
        // #577: rekordbox's MEMORY row loop button turns a memory loop into
        // the track's Active Loop (Kind 4), the previous one back to 0.
        let mut f = open();
        let track = track_id(1);
        let add = |f: &mut Fixture, in_ms| {
            apply(
                &mut f.writer,
                CueEdit::AddLoop { track: track.clone(), kind: CueKind::Memory, in_ms, out_ms: in_ms + 1_875, beat_loop: Some((4, 1)) },
            )
            .unwrap()
            .cue
        };
        let first = add(&mut f, 10_000);
        let second = add(&mut f, 40_000);
        let active = |f: &Fixture| -> Vec<u32> {
            f.cues(&track).iter().filter(|c| c.is_active_loop()).map(|c| c.position_ms).collect()
        };

        let change = apply(&mut f.writer, CueEdit::ActiveLoop { cue: first.clone(), on: true }).unwrap();
        assert_eq!(change.track, track);
        f.reload(&track);
        assert_eq!(active(&f), [10_000]);
        assert!(f.cues(&track).iter().all(Cue::is_memory), "still both memory loops");

        apply(&mut f.writer, CueEdit::ActiveLoop { cue: second.clone(), on: true }).unwrap();
        f.reload(&track);
        assert_eq!(active(&f), [40_000]);

        // Clearing the one that is not set is not an error: the button and
        // the database already agree.
        apply(&mut f.writer, CueEdit::ActiveLoop { cue: first, on: false }).unwrap();
        apply(&mut f.writer, CueEdit::ActiveLoop { cue: second, on: false }).unwrap();
        f.reload(&track);
        assert_eq!(active(&f), [] as [u32; 0]);

        let missing = apply(&mut f.writer, CueEdit::ActiveLoop { cue: "424242".into(), on: true }).unwrap_err();
        assert_eq!(missing.kind, ErrorKind::NotFound);
    }

    #[test]
    fn a_letter_past_p_is_refused_as_malformed_not_written() {
        let mut f = open();
        let track = track_id(0);
        let err = apply(
            &mut f.writer,
            CueEdit::Add { track: track.clone(), kind: CueKind::Hot('Q'), position_ms: 1 },
        )
        .unwrap_err();
        assert_eq!(err.kind, ErrorKind::Malformed);
        f.reload(&track);
        assert_eq!(f.cues(&track), [] as [rbl_index::Cue; 0]);
    }

    #[test]
    fn a_memory_cue_is_added_moved_and_deleted_and_the_index_follows() {
        let mut f = open();
        let track = track_id(2);

        let added = apply(
            &mut f.writer,
            CueEdit::Add { track: track.clone(), kind: CueKind::Memory, position_ms: 30_000 },
        )
        .unwrap();
        assert_eq!(added.track, track);
        f.reload(&added.track);
        let cues = f.cues(&track);
        assert_eq!(cues.len(), 1);
        assert_eq!(cues[0].id.to_string(), added.cue);
        assert!(cues[0].is_memory());

        let moved = apply(
            &mut f.writer,
            CueEdit::Move { cue: added.cue.clone(), position_ms: 45_000 },
        )
        .unwrap();
        assert_eq!(moved.track, track, "the track is found from the cue alone");
        f.reload(&moved.track);
        assert_eq!(f.cues(&track)[0].position_ms, 45_000);

        let deleted = apply(&mut f.writer, CueEdit::Delete { cue: added.cue.clone() }).unwrap();
        assert_eq!(deleted.track, track);
        f.reload(&deleted.track);
        assert_eq!(f.cues(&track), [] as [rbl_index::Cue; 0]);
    }

    #[test]
    fn a_hot_cue_lands_in_its_slot_and_a_loop_keeps_its_end() {
        let mut f = open();
        let track = track_id(1);
        apply(
            &mut f.writer,
            CueEdit::Add { track: track.clone(), kind: CueKind::Hot('D'), position_ms: 5_000 },
        )
        .unwrap();
        apply(
            &mut f.writer,
            CueEdit::AddLoop {
                track: track.clone(),
                kind: CueKind::Memory,
                in_ms: 8_000,
                out_ms: 12_000,
                beat_loop: Some((8, 1)),
            },
        )
        .unwrap();
        f.reload(&track);
        let cues = f.cues(&track);
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0].hot_letter(), Some('D'));
        assert_eq!(cues[0].out_ms, 0);
        assert!(cues[1].is_memory());
        assert_eq!((cues[1].position_ms, cues[1].out_ms), (8_000, 12_000));
    }

    #[test]
    fn the_browser_row_s_letters_follow_a_hot_cue_edit_without_a_reload() {
        // What `fetch_rows` hands the browser after an edit: the same
        // `rows_to_dto` over the same index, with only the track re-read.
        use crate::state::rows_to_dto;
        let mut f = open();
        let track = track_id(1);
        let row = f.library.row_of(&track).unwrap();
        let letters = |f: &Fixture| {
            rows_to_dto(&f.library, &[row], 0).remove(0).hot_cues.iter().map(|c| c.0).collect::<String>()
        };
        assert_eq!(letters(&f), "");

        let d = apply(
            &mut f.writer,
            CueEdit::Add { track: track.clone(), kind: CueKind::Hot('D'), position_ms: 9_000 },
        )
        .unwrap();
        apply(
            &mut f.writer,
            CueEdit::Add { track: track.clone(), kind: CueKind::Hot('A'), position_ms: 20_000 },
        )
        .unwrap();
        apply(
            &mut f.writer,
            CueEdit::Add { track: track.clone(), kind: CueKind::Memory, position_ms: 1_000 },
        )
        .unwrap();
        f.reload(&track);
        assert_eq!(letters(&f), "AD", "letter order, and the memory cue is not a letter");

        apply(&mut f.writer, CueEdit::Delete { cue: d.cue }).unwrap();
        f.reload(&track);
        assert_eq!(letters(&f), "A");
    }

    #[test]
    fn a_loop_that_ends_before_it_starts_is_refused_as_read_only() {
        // The writer's refusals all map onto `ReadOnly`, which is what the
        // interface shows in the status bar; nothing is written.
        let mut f = open();
        let track = track_id(1);
        let err = apply(
            &mut f.writer,
            CueEdit::AddLoop { track: track.clone(), kind: CueKind::Memory, in_ms: 9_000, out_ms: 9_000, beat_loop: None },
        )
        .unwrap_err();
        assert_eq!(err.kind, ErrorKind::ReadOnly);
        f.reload(&track);
        assert_eq!(f.cues(&track), [] as [rbl_index::Cue; 0]);
    }

    #[test]
    fn a_cue_that_is_not_there_is_not_found_rather_than_silently_done() {
        let mut f = open();
        let err = apply(&mut f.writer, CueEdit::Delete { cue: "404".to_owned() }).unwrap_err();
        assert_eq!(err.kind, ErrorKind::NotFound);
        let err = apply(&mut f.writer, CueEdit::Move { cue: "404".to_owned(), position_ms: 1 }).unwrap_err();
        assert_eq!(err.kind, ErrorKind::NotFound);
        // Deleting twice: the second time the cue has no owner to report.
        let track = track_id(0);
        let added = apply(
            &mut f.writer,
            CueEdit::Add { track, kind: CueKind::Memory, position_ms: 1 },
        )
        .unwrap();
        apply(&mut f.writer, CueEdit::Delete { cue: added.cue.clone() }).unwrap();
        let err = apply(&mut f.writer, CueEdit::Delete { cue: added.cue }).unwrap_err();
        assert_eq!(err.kind, ErrorKind::NotFound);
    }

    #[test]
    fn a_track_that_is_not_there_is_refused() {
        let mut f = open();
        let err = apply(
            &mut f.writer,
            CueEdit::Add { track: "no-such-track".to_owned(), kind: CueKind::Memory, position_ms: 1 },
        )
        .unwrap_err();
        assert_eq!(err.kind, ErrorKind::ReadOnly);
    }

    #[test]
    fn memory_cues_take_the_free_hot_slots_in_order_of_position() {
        let cue = |id: u32, kind: u8, position_ms: u32, out_ms: u32| Cue { id, position_ms, out_ms, kind, colour: 0, memory_colour: None };
        // B is taken; a loop and two plain memory cues, out of order.
        let cues = vec![cue(1, 2, 5_000, 0), cue(2, 0, 30_000, 0), cue(3, 0, 10_000, 14_000), cue(4, 0, 1_000, 0)];
        assert_eq!(conversion_plan(&cues), vec![('A', 1_000, 0), ('C', 10_000, 14_000), ('D', 30_000, 0)]);
        // Sixteen slots: the seventeenth memory cue has nowhere to go.
        let many: Vec<Cue> = (0..17).map(|i| cue(i, 0, i * 1000, 0)).collect();
        assert_eq!(conversion_plan(&many).len(), 16);
        assert_eq!(conversion_plan(&[cue(1, 1, 0, 0)]), [] as [(char, u32, u32); 0]);
    }
}
