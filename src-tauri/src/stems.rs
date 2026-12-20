//! Stems for a CDJ-2000NXS2 with the Stems firmware mod: Generate Stems and
//! Remove Stems in the track list's menu, and the stems an export carries.
//!
//! The player reads them from `CDJMODS/` on the USB, by the track ids of
//! `export.pdb`. Another program makes them, `stemkeszito` ([`tool`]); this
//! runs it and reads what it says back (docs/reference/stems.md). Separating
//! a track needs only the library's file, and the result is kept in a store
//! on this computer. Writing the stems needs the stick, after an export,
//! since only then does the track have its id there.
//!
//! One track's stems take some 200 MB on a stick, so only the tracks someone
//! asked for get them: Generate Stems marks them ([`Marks`]), and every
//! export to a stick that holds a marked track writes its stems too.
//!
//! Over LINK there is no stick, so the marked tracks' stems are also kept in
//! a folder on this computer, the stem bank ([`link_bank`]), which LINK
//! serves as a player's USB (`rbl_link::StemPlayer`). It is brought in line
//! with the marks when LINK is turned on and after Generate Stems and Remove
//! Stems ([`write_link_bank`]).
//!
//! A track without stems that is loaded on a deck, or played, gets them
//! without being asked ([`auto`]); those go to the stem bank only, not to any
//! stick.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::{Manager, State};

use crate::commands::{blocking, on_reserved_stick, source_audio};
use crate::error::{AppError, AppResult, ErrorKind};
use crate::state::AppState;

mod auto;

pub use auto::{ahead, loaded, played};

/// Names the stem maker to run instead of the installed one.
const TOOL_ENV: &str = "RBXPORT_STEM_TOOL";
/// `0` turns stems over LINK off: no stem bank is kept or served.
const LINK_ENV: &str = "RBXPORT_LINK_STEMS";
/// Names the stem bank's folder, in place of the one beside the backups.
const LINK_DIR_ENV: &str = "RBXPORT_LINK_STEMS_DIR";
/// How much of its disk the stem bank leaves free: it is on the computer's
/// own disk, not on a stick that is there to be filled.
const LINK_KEEP_FREE: u64 = 10_000_000_000;
/// What the stem bank is called where a stick's name goes.
const LINK_NAME: &str = "LINK";
/// How often a run looks whether it was asked to stop.
const CHECK_EVERY: Duration = Duration::from_millis(200);
/// How long the stem maker may take to stop by itself: it first finishes
/// bringing the stick's stems in line with the export.
const STOP_WITHIN: Duration = Duration::from_secs(30);

/// A track that did not get its stems, and why.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StemProblemDto {
    pub title: String,
    /// One of the stem maker's reasons (docs/reference/stems.md), such as
    /// `rate`, `space` or `error`.
    pub reason: String,
    pub detail: String,
}

/// What one run of the stem maker did.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StemsReportDto {
    /// Tracks that have their stems now.
    pub ready: u32,
    /// How many of those this run made; the rest had them already.
    pub made: u32,
    /// Tracks whose stems Remove Stems took off.
    pub removed: u32,
    pub problems: Vec<StemProblemDto>,
    /// Stop was pressed before every track had its turn.
    pub stopped: bool,
    /// Why the run ended early, or did not start.
    pub error: Option<String>,
}

/// What became of the stems on one connected stick.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StickStemsDto {
    pub name: String,
    pub report: StemsReportDto,
}

/// What Generate Stems did: to the tracks, and then on the connected sticks
/// that hold any of them.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StemsRunDto {
    pub tracks: StemsReportDto,
    pub sticks: Vec<StickStemsDto>,
}

/// How far Generate Stems is: tracks separated and written, of all of them.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StemsProgressDto {
    pub done: usize,
    pub total: usize,
}

// --- the stem maker -------------------------------------------------------

/// The stem maker: what `RBXPORT_STEM_TOOL` names, or the one its installer
/// puts in `~/.local/bin`.
fn tool() -> AppResult<PathBuf> {
    let chosen = std::env::var_os(TOOL_ENV).filter(|path| !path.is_empty()).map(PathBuf::from);
    chosen
        .or_else(|| dirs::home_dir().map(|home| home.join(".local/bin/stemkeszito")))
        .filter(|path| path.is_file())
        .ok_or_else(|| AppError::new(ErrorKind::NotFound, "The stem maker (stemkeszito) is not installed on this computer."))
}

/// A line the stem maker writes: what became of one item of the request, or
/// how the whole run ended.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Event {
    item: Option<usize>,
    state: String,
    reason: String,
    detail: String,
    removed: u32,
}

/// Runs the stem maker on one request, hands `hear` each item's events, and
/// returns the last line; none when `cancelled` ended the run before it.
fn ask(
    program: &Path,
    request: &serde_json::Value,
    cancelled: &dyn Fn() -> bool,
    hear: &mut dyn FnMut(usize, &Event),
) -> AppResult<Option<Event>> {
    ask_how(program, request, false, cancelled, hear)
}

/// [`ask`], and with `lowly` the stem maker takes only what the processor has
/// to spare, as for stems nobody is waiting for, so that a set which is
/// playing does not wait on them.
fn ask_how(
    program: &Path,
    request: &serde_json::Value,
    lowly: bool,
    cancelled: &dyn Fn() -> bool,
    hear: &mut dyn FnMut(usize, &Event),
) -> AppResult<Option<Event>> {
    let failed = |detail: String| AppError::new(ErrorKind::Internal, "The stem maker stopped unexpectedly.").with_detail(detail);
    let mut command = if lowly && cfg!(unix) {
        let mut command = Command::new("nice");
        command.args(["-n", "19"]).arg(program);
        command
    } else {
        Command::new(program)
    };
    let mut child = command
        .arg("gep")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| failed(format!("{}: {e}", program.display())))?;
    let (Some(mut stdin), Some(stdout), Some(mut stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take()) else {
        return Err(failed("no pipes".to_owned()));
    };
    // Each pipe is read on its own thread, so none can fill up and hold the
    // others while this one waits.
    let complaints = std::thread::spawn(move || {
        let mut said = Vec::new();
        let _ = stderr.read_to_end(&mut said);
        String::from_utf8_lossy(&said).trim().to_owned()
    });
    let (tell, lines) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if tell.send(line).is_err() {
                return;
            }
        }
    });
    // A stem maker that ended before reading this says why on its way out.
    let _ = stdin.write_all(format!("{request}\n").as_bytes());
    // Closing its input is what asks it to stop. It stays open until then,
    // and closes by itself when this application ends.
    let mut input = Some(stdin);
    let mut asked: Option<Instant> = None;
    let mut ended = None;
    loop {
        match lines.recv_timeout(CHECK_EVERY) {
            Ok(line) => match serde_json::from_str::<Event>(&line) {
                Ok(event) => match event.item {
                    Some(item) => hear(item, &event),
                    None => ended = Some(event),
                },
                Err(error) => tracing::warn!(%error, %line, "unreadable line from the stem maker"),
            },
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        match asked {
            None if cancelled() => {
                drop(input.take());
                asked = Some(Instant::now());
            }
            Some(at) if at.elapsed() > STOP_WITHIN => {
                let _ = child.kill();
            }
            _ => {}
        }
    }
    drop(input);
    let status = child.wait().map_err(|e| failed(e.to_string()))?;
    let said = complaints.join().unwrap_or_default();
    if !said.is_empty() {
        tracing::info!(%status, %said, "the stem maker's own output");
    }
    match ended {
        Some(event) if event.state == "end" => Ok(Some(event)),
        Some(event) => Err(AppError::new(
            ErrorKind::Internal,
            match event.reason.as_str() {
                "index" => "The stems on this USB are another program's or damaged, and were left as they are.",
                "link" => "The folder of the stems for LINK holds a file that is not the stem maker's, and was left as it is.",
                "store" => "The stem store on this computer cannot be used.",
                "model" => "The separation model could not be loaded.",
                _ => "The stem maker could not do this.",
            },
        )
        .with_detail(event.detail)),
        None if asked.is_some() => Ok(None),
        None => Err(failed(format!("{status}: {}", tail(&said, 600)))),
    }
}

/// The last `most` characters of `text`: a traceback's end says what failed.
fn tail(text: &str, most: usize) -> String {
    text.chars().skip(text.chars().count().saturating_sub(most)).collect()
}

/// Runs one request and adds up what became of `titles`, its items in order.
/// `hear` gets each item's events too.
fn report(
    program: &Path,
    request: &serde_json::Value,
    titles: &[String],
    cancelled: &dyn Fn() -> bool,
    hear: &mut dyn FnMut(usize, &Event),
) -> StemsReportDto {
    let mut report = StemsReportDto::default();
    let ended = ask(program, request, cancelled, &mut |item, event| {
        match event.state.as_str() {
            "start" => {}
            "ready" => report.ready += 1,
            "done" => {
                report.ready += 1;
                report.made += 1;
            }
            _ => report.problems.push(StemProblemDto {
                title: titles.get(item).cloned().unwrap_or_default(),
                reason: event.reason.clone(),
                detail: event.detail.clone(),
            }),
        }
        hear(item, event);
    });
    match ended {
        Ok(Some(end)) => report.removed = end.removed,
        Ok(None) => report.stopped = true,
        Err(error) => {
            tracing::warn!(%error, detail = error.detail.as_deref().unwrap_or(""), "stems");
            report.error = Some(error.full_message());
        }
    }
    report
}

/// A run that could not start.
fn refused(error: &AppError) -> StemsReportDto {
    StemsReportDto { error: Some(error.full_message()), ..StemsReportDto::default() }
}

// --- which tracks have stems ----------------------------------------------

/// The tracks that get stems on every stick they are exported to, as
/// `djmdContent.ID`s under their library's id (`djmdProperty.DBID`).
type Marks = BTreeMap<u64, BTreeSet<u64>>;

static MARKS: Mutex<()> = Mutex::new(());

fn marks_path(state: &AppState) -> PathBuf {
    state.backup_dir().join("stems.json")
}

fn read_marks(state: &AppState) -> Marks {
    std::fs::read(marks_path(state)).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

/// Changes the marks of one library.
fn change_marks<T>(state: &AppState, library: u64, change: impl FnOnce(&mut BTreeSet<u64>) -> T) -> AppResult<()> {
    let _one_at_a_time = MARKS.lock();
    let mut marks = read_marks(state);
    change(marks.entry(library).or_default());
    let bytes = serde_json::to_vec(&marks).map_err(|e| AppError::internal(e.to_string()))?;
    std::fs::create_dir_all(state.backup_dir())
        .and_then(|()| rbl_core::durable::write(&marks_path(state), &bytes))
        .map_err(|e| AppError::new(ErrorKind::ReadOnly, "The list of tracks with stems could not be saved.").with_detail(e.to_string()))
}

fn library_id(state: &AppState) -> AppResult<u64> {
    state
        .read_db(|db| rbl_db::export_info::db_id(db.connection()))
        .map_err(|e| AppError::internal(e.to_string()))
}

/// What the stems that make themselves ([`auto`]) keep for one library,
/// in `stems-auto.json` beside `stems.json`, as `{"<djmdProperty.DBID>": …}`.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Own {
    /// Tracks whose stems made themselves. They are in the
    /// stem bank for LINK, and on no stick: a stick gets the stems of the
    /// tracks someone marked, which takes some 200 MB a track of it.
    made: BTreeSet<u64>,
    /// Tracks whose stems someone took off. They do not make themselves again,
    /// until someone generates them.
    declined: BTreeSet<u64>,
}

fn own_path(state: &AppState) -> PathBuf {
    state.backup_dir().join("stems-auto.json")
}

fn read_own(state: &AppState) -> BTreeMap<u64, Own> {
    std::fs::read(own_path(state)).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

/// Changes what one library keeps of its own. Nothing is written for a
/// library that has nothing to keep, so one that never uses this has no file.
fn change_own<T>(state: &AppState, library: u64, change: impl FnOnce(&mut Own) -> T) -> AppResult<T> {
    let _one_at_a_time = MARKS.lock();
    let mut all = read_own(state);
    let own = all.entry(library).or_default();
    let changed = change(own);
    if own.made.is_empty() && own.declined.is_empty() {
        all.remove(&library);
    }
    if all.is_empty() && !own_path(state).exists() {
        return Ok(changed);
    }
    let bytes = serde_json::to_vec(&all).map_err(|e| AppError::internal(e.to_string()))?;
    std::fs::create_dir_all(state.backup_dir())
        .and_then(|()| rbl_core::durable::write(&own_path(state), &bytes))
        .map_err(|e| AppError::new(ErrorKind::ReadOnly, "The list of tracks whose stems made themselves could not be saved.").with_detail(e.to_string()))?;
    Ok(changed)
}

// --- sticks ---------------------------------------------------------------

/// A track on a stick: its id in `export.pdb`, the library's, and its title.
struct OnStick {
    export_id: u32,
    title: String,
}

/// The tracks of `ids` a stick holds, when its export is from `library`.
fn on_stick(state: &AppState, stick: &Path, library: u64, ids: &BTreeSet<u64>) -> Vec<OnStick> {
    let Some(manifest) = rbl_export::Manifest::load(stick).filter(|m| m.db_id == library) else { return Vec::new() };
    let index = state.library().ok();
    manifest
        .tracks
        .into_iter()
        .filter(|track| track.library_id != 0 && ids.contains(&track.library_id))
        .map(|track| OnStick {
            export_id: track.export_id,
            title: index
                .as_ref()
                .and_then(|index| index.row_of_id(track.library_id).map(|row| index.title.get(row as usize).to_owned()))
                .unwrap_or(track.audio),
        })
        .collect()
}

/// Brings a stick's stems in line with its export: takes off those of tracks
/// that are no longer on it and those of `remove`, then writes the missing
/// ones of `make`. `progress` hears how many of `make` are done, and the
/// title of the one it is on.
fn write_to_stick(
    program: &Path,
    stick: &Path,
    make: &[OnStick],
    remove: &[OnStick],
    cancelled: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(usize, &str),
) -> StemsReportDto {
    let ids = |tracks: &[OnStick]| tracks.iter().map(|track| track.export_id).collect::<Vec<_>>();
    let titles: Vec<String> = make.iter().map(|track| track.title.clone()).collect();
    let request = json!({ "stick": stick, "make": ids(make), "remove": ids(remove) });
    let report = report(program, &request, &titles, cancelled, &mut |item, event| {
        if event.state == "start" {
            progress(item, titles.get(item).map_or("", String::as_str));
        }
    });
    progress(make.len(), "");
    report
}

fn has_stems(stick: &Path) -> bool {
    stick.join("CDJMODS/index.json").is_file()
}

/// What an export does about stems, once the stick holds its new library.
///
/// It runs for every stick that has stems, marked tracks or not: a track
/// that leaves a stick gives its id to a later one (`assign_ids` in
/// `rbl-export`), and the player would then play the stems of the one over
/// the other. `None` is a stick that has nothing to do with stems.
pub(crate) fn after_export<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    stick: &Path,
    cancelled: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(&rbl_export::ExportProgress),
) -> Option<StemsReportDto> {
    let state = app.try_state::<Arc<AppState>>()?;
    let library = rbl_export::Manifest::load(stick)?.db_id;
    let marked = read_marks(&state).remove(&library).unwrap_or_default();
    let make = if marked.is_empty() { Vec::new() } else { on_stick(&state, stick, library, &marked) };
    if make.is_empty() && !has_stems(stick) {
        return None;
    }
    let program = match tool() {
        Ok(program) => program,
        Err(error) => return Some(refused(&error)),
    };
    let total = make.len();
    Some(write_to_stick(&program, stick, &make, &[], cancelled, &mut |done, title| {
        progress(&rbl_export::ExportProgress { stage: "stems", unit: "stems", done, total, title: title.to_owned(), ..Default::default() });
    }))
}

// --- stems over LINK --------------------------------------------------------

/// The stem bank: the folder that holds for LINK what `CDJMODS/` holds on a
/// stick, the stems of the marked tracks by the ids a player knows them by
/// over LINK. Beside the backups where the application's folder has the
/// usual shape, in the state folder otherwise. `None` when stems over LINK
/// are turned off (`RBXPORT_LINK_STEMS=0`).
pub(crate) fn link_bank(state: &AppState) -> Option<PathBuf> {
    if std::env::var(LINK_ENV).is_ok_and(|value| matches!(value.trim(), "0" | "off" | "false" | "no")) {
        return None;
    }
    if let Some(chosen) = std::env::var_os(LINK_DIR_ENV).filter(|path| !path.is_empty()) {
        return Some(PathBuf::from(chosen));
    }
    let state_dir = state.backup_dir();
    let beside = state_dir
        .parent()
        .filter(|parent| state_dir.file_name().is_some_and(|name| name == "backups") && parent.file_name().is_some_and(|name| name == "rbxport"));
    Some(beside.unwrap_or(state_dir).join("link-stems"))
}

/// A track's `.EXT` analysis file, the one a player gets its waveform from;
/// `None` for a track that was not analysed.
fn analysis_file(share_root: &Path, extras: &rbl_db::export_info::TrackExtras) -> Option<PathBuf> {
    let facts = extras.analysis.as_ref().filter(|facts| !facts.analysis_path.is_empty())?;
    Some(rbl_anlz::sibling(&rbl_anlz::resolve(share_root, &facts.analysis_path), "EXT"))
}

/// Brings the stem bank in line with the marked tracks of the open library:
/// takes out the stems of tracks no longer marked and writes the missing
/// ones. The report counts the tracks of `counted`, or all of them when it
/// is `None`; `progress` hears how many of those are done and the title of
/// the one it is on. `None` when there is no stem bank, or nothing to keep
/// in one that was never made.
fn write_link_bank(
    state: &AppState,
    program: &Path,
    counted: Option<&BTreeSet<u64>>,
    cancelled: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(usize, &str),
) -> AppResult<Option<StemsReportDto>> {
    let Some(bank) = link_bank(state) else { return Ok(None) };
    let library = library_id(state)?;
    let index = state.library()?;
    let mut marked = read_marks(state).remove(&library).unwrap_or_default();
    // The stems that made themselves are in the bank like the marked ones.
    marked.extend(read_own(state).remove(&library).map(|own| own.made).unwrap_or_default());
    let names: Vec<String> = marked.iter().map(u64::to_string).collect();
    let extras = state
        .read_db(|db| rbl_db::export_info::track_extras(db.connection(), &names))
        .map_err(|e| AppError::internal(e.to_string()))?;
    let share_root = state.share_root();
    let is_counted = |id: u64| counted.is_none_or(|ids| ids.contains(&id));
    let mut report = StemsReportDto::default();
    let (mut ids, mut titles, mut tracks) = (Vec::new(), Vec::new(), Vec::new());
    for (&id, name) in marked.iter().zip(&names) {
        // A player names a track over LINK by a 32-bit number.
        let (Ok(number), Some(row)) = (u32::try_from(id), index.row_of_id(id)) else { continue };
        let row = row as usize;
        let title = index.title.get(row).to_owned();
        let extra = extras.get(name);
        let alternates = extra.map_or(&[][..], |extra| &extra.alternate_paths);
        let source = source_audio(index.folder_path.get(row), alternates);
        // A file that is not there now is asked for all the same: its disk may
        // be unplugged. The stem maker says it is missing and leaves the
        // track's stems alone, where a track left out loses them.
        if !source.is_absolute() {
            // Left out of the request, which the stem maker refuses whole
            // for a path it cannot follow.
            if is_counted(id) {
                report.problems.push(StemProblemDto { title, reason: "missing".to_owned(), detail: source.display().to_string() });
            }
            continue;
        }
        tracks.push(json!({
            "id": number,
            "source": source,
            "title": title,
            "duration": index.length_sec.get(row).copied().unwrap_or(0),
            // What a player shows with a stem muted is drawn to fit this.
            "analysis": extra.and_then(|extra| analysis_file(&share_root, extra)),
        }));
        ids.push(id);
        titles.push(title);
    }
    if tracks.is_empty() && !has_stems(&bank) {
        return Ok((!report.problems.is_empty()).then_some(report));
    }
    let request = json!({ "link": bank, "tracks": tracks, "keep_free": LINK_KEEP_FREE });
    let mut done = 0;
    let ended = ask(program, &request, cancelled, &mut |item, event| {
        let Some(&id) = ids.get(item).filter(|id| is_counted(**id)) else { return };
        let title = titles.get(item).map_or("", String::as_str);
        match event.state.as_str() {
            "start" => {
                progress(done, title);
                return;
            }
            "ready" => report.ready += 1,
            "done" => {
                report.ready += 1;
                report.made += 1;
                tracing::info!(track = id, title, "stems written to the stem bank for LINK");
            }
            _ => report.problems.push(StemProblemDto {
                title: title.to_owned(),
                reason: event.reason.clone(),
                detail: event.detail.clone(),
            }),
        }
        done += 1;
    });
    match ended {
        Ok(Some(end)) => report.removed = end.removed,
        Ok(None) => report.stopped = true,
        Err(error) => {
            tracing::warn!(%error, detail = error.detail.as_deref().unwrap_or(""), "stems for LINK");
            report.error = Some(error.full_message());
        }
    }
    progress(done, "");
    join_link(state);
    Ok(Some(report))
}

/// Puts the stem player on the link once the bank holds a track's stems, if
/// LINK is on and it is not there yet. It needs an address of its own on the
/// network adapter for as long as LINK is on (`rbl_link::stem_address`), so
/// a computer with no stems for LINK is left as it is. Takes about a second,
/// for which the state is not locked: LINK may be turned off meanwhile, and
/// the address then goes back at once.
fn join_link(state: &AppState) {
    let Some(bank) = link_bank(state) else { return };
    if rbl_link::stem_bank_tracks(&bank).is_empty() {
        return;
    }
    let Some(interface) = state.with_link(crate::link::Session::without_stem_player).flatten() else { return };
    let Ok(library) = state.library() else { return };
    let joined = rbl_link::stem_port_free()
        .map_err(|error| error.to_string())
        .and_then(|()| rbl_link::stem_address::hold(&interface))
        .and_then(|address| {
            let setup = rbl_link::StemSetup { bank, address, portmap: rbl_link::PLAYER_PORTMAP_PORT };
            state
                .with_link(|session| {
                    // Another session by now, on another adapter: its own
                    // start sees to it.
                    if session.without_stem_player().is_some_and(|now| now == interface) {
                        session.attach_stems(&library, setup)
                    } else {
                        Ok(())
                    }
                })
                .unwrap_or(Ok(()))
        });
    if let Err(problem) = &joined {
        tracing::warn!(%problem, "no stems over LINK");
    }
    state.with_link(|session| session.set_stems_problem(joined.err()));
}

/// LINK was turned on: what the stem bank holds goes out on it, and then the
/// bank is brought in line with the marks, behind everything else, so a
/// track marked before this computer kept a stem bank has its stems over
/// LINK without being generated again. A run someone starts meanwhile takes
/// over ([`Running::begin`]), and ends with the same work.
pub(crate) fn link_started(state: &Arc<AppState>) {
    if link_bank(state).is_none() {
        return;
    }
    let state = Arc::clone(state);
    std::thread::spawn(move || {
        join_link(&state);
        let Ok(program) = tool() else { return };
        let Some(running) = Running::begin_unasked() else { return };
        match write_link_bank(&state, &program, None, &|| running.cancelled(), &mut |_, _| {}) {
            Ok(Some(report)) => tracing::info!(
                ready = report.ready,
                made = report.made,
                removed = report.removed,
                problems = report.problems.len(),
                stopped = report.stopped,
                error = report.error.as_deref().unwrap_or(""),
                "the stem bank for LINK was brought in line with the marked tracks"
            ),
            Ok(None) => {}
            Err(error) => tracing::warn!(%error, "the stem bank for LINK could not be looked at"),
        }
    });
}

// --- the commands ---------------------------------------------------------

/// The run Stop ends, and whether nobody asked for it (the one LINK starts,
/// [`link_started`]); there is one at a time.
static RUNNING: Mutex<Option<(Arc<AtomicBool>, bool)>> = Mutex::new(None);
/// How long a run someone asked for waits for an unasked one to stop.
const TAKE_OVER_WITHIN: Duration = Duration::from_secs(40);

struct Running(Arc<AtomicBool>);

impl Running {
    /// Begins a run someone asked for. An unasked one is stopped first and
    /// waited for: what it was doing, this run does at its end.
    fn begin() -> AppResult<Self> {
        let asked = Instant::now();
        loop {
            {
                let mut running = RUNNING.lock();
                match running.as_ref() {
                    None => {
                        let cancel = Arc::new(AtomicBool::new(false));
                        *running = Some((Arc::clone(&cancel), false));
                        return Ok(Self(cancel));
                    }
                    Some((cancel, true)) if asked.elapsed() < TAKE_OVER_WITHIN => cancel.store(true, Ordering::Relaxed),
                    Some(_) => return Err(AppError::new(ErrorKind::ReadOnly, "Stems are already being generated.")),
                }
            }
            std::thread::sleep(CHECK_EVERY);
        }
    }

    /// Begins a run nobody asked for, unless one is going.
    fn begin_unasked() -> Option<Self> {
        let mut running = RUNNING.lock();
        if running.is_some() {
            return None;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        *running = Some((Arc::clone(&cancel), true));
        Some(Self(cancel))
    }

    fn cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        *RUNNING.lock() = None;
    }
}

/// Stops Generate Stems: the tracks already done keep their stems.
#[tauri::command]
pub fn cancel_stems() {
    if let Some((cancel, _)) = RUNNING.lock().as_ref() {
        cancel.store(true, Ordering::Relaxed);
    }
}

/// Generate Stems: separates the tracks into the store on this computer,
/// marks them, and writes the stems to the connected sticks that hold them.
/// The other sticks get theirs at the end of the export that brings the
/// tracks ([`after_export`]). Progress goes out as `stems:progress`.
#[tauri::command]
pub async fn generate_stems<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: State<'_, Arc<AppState>>,
    tracks: Vec<String>,
) -> AppResult<StemsRunDto> {
    let state = Arc::clone(&state);
    blocking("generate_stems", move || {
        let program = tool()?;
        let running = Running::begin()?;
        let sticks = || rbl_devices::list().into_iter().map(|device| (device.name, device.mount_point)).collect();
        generate(&app, &state, &program, &sticks, &tracks, &|| running.cancelled())
    })
    .await
}

fn generate<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    state: &AppState,
    program: &Path,
    sticks: &dyn Fn() -> Vec<(String, PathBuf)>,
    tracks: &[String],
    cancelled: &dyn Fn() -> bool,
) -> AppResult<StemsRunDto> {
    let library = library_id(state)?;
    let index = state.library()?;
    let extras = state
        .read_db(|db| rbl_db::export_info::track_extras(db.connection(), tracks))
        .map_err(|e| AppError::internal(e.to_string()))?;
    let (mut ids, mut titles, mut files) = (Vec::new(), Vec::new(), Vec::new());
    for track in tracks {
        let (Ok(id), Some(row)) = (track.parse::<u64>(), index.row_of(track)) else { continue };
        let alternates = extras.get(track).map_or(&[][..], |extra| &extra.alternate_paths);
        ids.push(id);
        titles.push(index.title.get(row as usize).to_owned());
        files.push(source_audio(index.folder_path.get(row as usize), alternates));
    }
    let chosen: BTreeSet<u64> = ids.iter().copied().collect();
    // The stem bank for LINK is written like one more stick, after the others.
    let for_link = if link_bank(state).is_some() { ids.len() } else { 0 };
    let to_write: usize =
        sticks().iter().map(|(_, stick)| on_stick(state, stick, library, &chosen).len()).sum::<usize>() + for_link;
    let progress = |done: usize, total: usize| {
        let _ = tauri::Emitter::emit(app, "stems:progress", StemsProgressDto { done, total });
    };
    progress(0, ids.len() + to_write);

    let mut finished = BTreeSet::new();
    let separated = report(program, &json!({ "store": files }), &titles, cancelled, &mut |item, event| {
        if event.state == "start" {
            return;
        }
        if let Some(&id) = ids.get(item).filter(|_| matches!(event.state.as_str(), "ready" | "done")) {
            // Marked as it goes: an export meanwhile takes the stems that
            // are done, and a run that ends early keeps them.
            if let Err(error) = change_marks(state, library, |marks| marks.insert(id)) {
                tracing::warn!(%error, "stems");
            }
            // Asked for, so it is marked now, whatever it was before.
            if let Err(error) = change_own(state, library, |own| (own.made.remove(&id), own.declined.remove(&id))) {
                tracing::warn!(%error, "stems");
            }
            finished.insert(id);
        }
        progress(item + 1, ids.len() + to_write);
    });

    let mut run = StemsRunDto { tracks: separated, sticks: Vec::new() };
    let mut written = 0;
    for (name, stick) in sticks() {
        let make = on_stick(state, &stick, library, &finished);
        if make.is_empty() || cancelled() {
            continue;
        }
        let report = on_reserved_stick(app, &stick, |stopped, show| {
            write_to_stick(program, &stick, &make, &[], &|| cancelled() || stopped(), &mut |done, title| {
                show(done, make.len(), title);
                progress(ids.len() + written + done, ids.len() + to_write.max(written + make.len()));
            })
        });
        written += make.len();
        run.sticks.push(StickStemsDto { name, report: report.unwrap_or_else(|error| refused(&error)) });
    }
    if !finished.is_empty() && !cancelled() {
        let report = write_link_bank(state, program, Some(&finished), cancelled, &mut |done, _| {
            progress(ids.len() + written + done, ids.len() + to_write.max(written + for_link));
        });
        match report {
            Ok(Some(report)) => run.sticks.push(StickStemsDto { name: LINK_NAME.to_owned(), report }),
            Ok(None) => {}
            Err(error) => run.sticks.push(StickStemsDto { name: LINK_NAME.to_owned(), report: refused(&error) }),
        }
    }
    Ok(run)
}

/// Remove Stems: the tracks no longer get stems, and the connected sticks
/// that hold them give theirs up. What the store on this computer has stays,
/// so generating them again takes no time.
#[tauri::command]
pub async fn remove_stems<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: State<'_, Arc<AppState>>,
    tracks: Vec<String>,
) -> AppResult<Vec<StickStemsDto>> {
    let state = Arc::clone(&state);
    blocking("remove_stems", move || {
        let program = tool()?;
        let sticks = rbl_devices::list().into_iter().map(|device| (device.name, device.mount_point)).collect();
        remove(&app, &state, &program, sticks, &tracks)
    })
    .await
}

fn remove<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    state: &AppState,
    program: &Path,
    sticks: Vec<(String, PathBuf)>,
    tracks: &[String],
) -> AppResult<Vec<StickStemsDto>> {
    let library = library_id(state)?;
    let chosen: BTreeSet<u64> = tracks.iter().filter_map(|track| track.parse().ok()).collect();
    change_marks(state, library, |marks| marks.retain(|id| !chosen.contains(id)))?;
    change_own(state, library, |own| {
        for &id in &chosen {
            own.made.remove(&id);
            own.declined.insert(id);
        }
    })?;
    let mut done = Vec::new();
    for (name, stick) in sticks {
        let held = on_stick(state, &stick, library, &chosen);
        if held.is_empty() || !has_stems(&stick) {
            continue;
        }
        let report = on_reserved_stick(app, &stick, |stopped, _| write_to_stick(program, &stick, &[], &held, stopped, &mut |_, _| {}));
        done.push(StickStemsDto { name, report: report.unwrap_or_else(|error| refused(&error)) });
    }
    // The stem bank for LINK gives them up too. Counting none of the tracks
    // that stay: only what was taken out is news here.
    match write_link_bank(state, program, Some(&BTreeSet::new()), &|| false, &mut |_, _| {}) {
        Ok(Some(report)) if report.removed > 0 || report.error.is_some() => {
            done.push(StickStemsDto { name: LINK_NAME.to_owned(), report });
        }
        Ok(_) => {}
        Err(error) => done.push(StickStemsDto { name: LINK_NAME.to_owned(), report: refused(&error) }),
    }
    Ok(done)
}
