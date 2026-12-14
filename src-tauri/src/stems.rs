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

/// Names the stem maker to run instead of the installed one.
const TOOL_ENV: &str = "RBXPORT_STEM_TOOL";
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
    let failed = |detail: String| AppError::new(ErrorKind::Internal, "The stem maker stopped unexpectedly.").with_detail(detail);
    let mut child = Command::new(program)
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

// --- the commands ---------------------------------------------------------

/// The run Stop ends; there is one at a time.
static RUNNING: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);

struct Running(Arc<AtomicBool>);

impl Running {
    fn begin() -> AppResult<Self> {
        let mut running = RUNNING.lock();
        if running.is_some() {
            return Err(AppError::new(ErrorKind::ReadOnly, "Stems are already being generated."));
        }
        let cancel = Arc::new(AtomicBool::new(false));
        *running = Some(Arc::clone(&cancel));
        Ok(Self(cancel))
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
    if let Some(cancel) = RUNNING.lock().as_ref() {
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
    let to_write: usize = sticks().iter().map(|(_, stick)| on_stick(state, stick, library, &chosen).len()).sum();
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
    let mut done = Vec::new();
    for (name, stick) in sticks {
        let held = on_stick(state, &stick, library, &chosen);
        if held.is_empty() || !has_stems(&stick) {
            continue;
        }
        let report = on_reserved_stick(app, &stick, |stopped, _| write_to_stick(program, &stick, &[], &held, stopped, &mut |_, _| {}));
        done.push(StickStemsDto { name, report: report.unwrap_or_else(|error| refused(&error)) });
    }
    Ok(done)
}
