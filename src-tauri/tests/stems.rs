//! Generate Stems and Remove Stems, end to end: a fixture library, folders
//! standing for USBs, and a script standing for the stem maker, which logs
//! what it is asked and answers what the test prepared.
//!
//! Its own binary, with one test: the stem maker and the USBs are named in
//! the process's environment.
#![cfg(unix)]
#![allow(clippy::pedantic, clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rbl_db::fixture::{self, track_id, Shape};
use rbl_db::LibraryLocation;
use rbxport_lib::commands;
use rbxport_lib::dto::ExportReportDto;
use rbxport_lib::state::AppState;
use rbxport_lib::stems::{self, StemsRunDto};
use rbxport_lib::{AppResult, ErrorKind};
use serde_json::{json, Value};
use tauri::test::MockRuntime;
use tauri::{Listener, Manager};

/// Answers with the file named after the request's kind; with a `hang` file
/// beside it, goes on until its input closes, as the real one does.
const STEM_MAKER: &str = r#"#!/bin/sh
here=$(dirname "$0")
read -r request
printf '%s\n' "$request" >> "$here/requests"
case $request in *'"store"'*) kind=store ;; *'"link"'*) kind=link ;; *) kind=stick ;; esac
cat "$here/$kind"
[ -e "$here/hang" ] && { cat > /dev/null; exit 130; }
echo "boom" >&2
"#;

struct Rig {
    dir: tempfile::TempDir,
    library: LibraryLocation,
    app: tauri::AppHandle<MockRuntime>,
}

fn run<T>(future: impl std::future::Future<Output = T>) -> T {
    tauri::async_runtime::block_on(future)
}

impl Rig {
    /// The app comes apart from it: only its handle can be shared by threads.
    fn new() -> (Self, tauri::App<MockRuntime>) {
        let dir = tempfile::tempdir().unwrap();
        let shape = Shape::default();
        let location = fixture::build(dir.path(), shape).unwrap();
        for index in 0..shape.tracks {
            let file = dir.path().join(format!("{index}.mp3"));
            std::fs::write(&file, [u8::try_from(index).unwrap(); 64]).unwrap();
            fixture::point_at_audio(&location, index, file.to_str().unwrap(), 20).unwrap();
        }
        let state = AppState::with_backups(dir.path().join("backups"));
        let db = rbl_db::Library::open(location.clone(), rbl_db::OpenMode::ReadOnly).unwrap();
        let (library, _) = rbl_index::load(&db).unwrap();
        state.set_library(library, false, db.schema().db_version, 0, location.clone());
        let app = tauri::test::mock_app();
        app.manage(Arc::new(state));

        std::fs::create_dir(dir.path().join("maker")).unwrap();
        let maker = dir.path().join("maker/stemkeszito");
        std::fs::write(&maker, STEM_MAKER).unwrap();
        std::fs::set_permissions(&maker, std::fs::Permissions::from_mode(0o755)).unwrap();
        for stick in ["A", "B"] {
            std::fs::create_dir(dir.path().join(stick)).unwrap();
        }
        (Self { dir, library: location, app: app.handle().clone() }, app)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn export(&self, stick: &str, tracks: &[&str]) -> ExportReportDto {
        let tracks = tracks.iter().map(|id| (*id).to_owned()).collect();
        run(commands::export_tracks_to_device(
            self.app.clone(), self.app.state(), tracks, self.path(stick).display().to_string(), None, None,
        ))
        .unwrap()
    }

    fn generate(&self, tracks: &[&str]) -> AppResult<StemsRunDto> {
        run(stems::generate_stems(self.app.clone(), self.app.state(), tracks.iter().map(|id| (*id).to_owned()).collect()))
    }

    /// What the stem maker answers to the next requests of a kind.
    fn answer(&self, kind: &str, lines: &[Value]) {
        let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
        std::fs::write(self.path("maker").join(kind), text).unwrap();
    }

    /// What it has been asked since the last look.
    fn asked(&self) -> Vec<Value> {
        let log = self.path("maker/requests");
        let text = std::fs::read_to_string(&log).unwrap_or_default();
        let _ = std::fs::remove_file(log);
        text.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
    }
}

/// The id a player sees for a track on a stick.
fn id_on(stick: &Path, track: &str) -> u32 {
    let manifest = rbl_export::Manifest::load(stick).unwrap();
    manifest.tracks.iter().find(|t| t.library_id.to_string() == track).unwrap().export_id
}

fn line(item: usize, state: &str, reason: &str) -> Value {
    json!({ "item": item, "state": state, "reason": reason, "detail": "" })
}

#[test]
fn stems_follow_their_tracks_onto_every_stick() {
    let (rig, _app) = Rig::new();
    std::env::set_var("RBXPORT_STEM_TOOL", rig.path("maker/stemkeszito"));
    std::env::set_var("RB_LITE_FAKE_VOLUMES", format!("{}:{}", rig.path("A").display(), rig.path("B").display()));
    // The sticks by themselves first; LINK has its turn further down.
    std::env::set_var("RBXPORT_LINK_STEMS", "0");
    let end = json!({ "state": "end", "removed": 0 });
    let (one, two, three) = (track_id(1), track_id(2), track_id(3));
    let seen: Arc<Mutex<Vec<Value>>> = Arc::default();
    let hear = Arc::clone(&seen);
    rig.app.listen("stems:progress", move |event| hear.lock().unwrap().push(serde_json::from_str(event.payload()).unwrap()));

    // A library and a stick nobody asked stems for never meet the stem maker.
    assert!(rig.export("A", &[&one]).stems.is_none());
    assert!(rig.asked().is_empty());

    // Generate Stems: every track into the store, then onto the connected
    // stick that holds one of those that worked out.
    rig.answer("store", &[
        line(0, "start", ""), line(0, "done", ""), line(1, "start", ""), line(1, "ready", ""),
        line(2, "start", ""), line(2, "skipped", "rate"), end.clone(),
    ]);
    rig.answer("stick", &[line(0, "start", ""), line(0, "done", ""), end.clone()]);
    let done = rig.generate(&[&one, &two, &three]).unwrap();
    assert_eq!((done.tracks.ready, done.tracks.made, done.tracks.stopped, &done.tracks.error), (2, 1, false, &None));
    assert_eq!((done.tracks.problems[0].title.as_str(), done.tracks.problems[0].reason.as_str()), ("3", "rate"));
    assert_eq!(done.sticks.iter().map(|s| (s.name.as_str(), s.report.made)).collect::<Vec<_>>(), [("A", 1)]);
    assert_eq!(rig.asked(), [
        json!({ "store": [rig.path("1.mp3"), rig.path("2.mp3"), rig.path("3.mp3")] }),
        json!({ "stick": rig.path("A"), "make": [id_on(&rig.path("A"), &one)], "remove": [] }),
    ]);
    // Three tracks to separate and one to write: four steps, in order.
    let steps: Vec<_> = seen.lock().unwrap().drain(..).map(|p| (p["done"].as_u64().unwrap(), p["total"].as_u64().unwrap())).collect();
    assert_eq!(steps, [(0, 4), (1, 4), (2, 4), (3, 4), (3, 4), (4, 4)]);
    let job = commands::export_progress().into_iter().find(|job| job.path == rig.path("A").display().to_string()).unwrap();
    assert_eq!((job.state, job.unit, job.can_cancel), ("done", "stems", false));

    // An export to another stick carries the stems of the tracks that have
    // them, and says how many it wrote.
    let written = rig.export("B", &[&two, &three]).stems.expect("the stems of track 2");
    assert_eq!((written.ready, written.made), (1, 1));
    assert_eq!(rig.asked(), [json!({ "stick": rig.path("B"), "make": [id_on(&rig.path("B"), &two)], "remove": [] })]);

    // Remove Stems: off the stick that has them, and off later exports. The
    // stick's stems are still checked against what each export left on it.
    std::fs::create_dir(rig.path("B/CDJMODS")).unwrap();
    std::fs::write(rig.path("B/CDJMODS/index.json"), "{}").unwrap();
    rig.answer("stick", &[json!({ "state": "end", "removed": 1 })]);
    let removed = run(stems::remove_stems(rig.app.clone(), rig.app.state(), vec![two.clone()])).unwrap();
    assert_eq!(removed.iter().map(|s| (s.name.as_str(), s.report.removed)).collect::<Vec<_>>(), [("B", 1)]);
    assert_eq!(rig.asked(), [json!({ "stick": rig.path("B"), "make": [], "remove": [id_on(&rig.path("B"), &two)] })]);
    rig.answer("stick", &[end.clone()]);
    assert_eq!(rig.export("B", &[&two]).stems.unwrap().ready, 0);
    assert_eq!(rig.asked(), [json!({ "stick": rig.path("B"), "make": [], "remove": [] })]);

    // Trouble with the stems is told, and leaves the export itself complete.
    rig.answer("stick", &[json!({ "state": "error", "reason": "index", "detail": "why" })]);
    let report = rig.export("B", &[&one]);
    let error = report.stems.unwrap().error.unwrap();
    assert!(report.verified && error.contains("left as they are") && error.ends_with("why"), "{error}");
    rig.answer("store", &[]);
    let error = rig.generate(&[&one]).unwrap().tracks.error.unwrap();
    assert!(error.contains("stopped unexpectedly") && error.ends_with("boom"), "{error}");

    // Stop ends the stem maker by closing its input; what was done by then
    // keeps its stems. A second run meanwhile is refused.
    rig.answer("store", &[line(0, "done", "")]);
    std::fs::write(rig.path("maker/hang"), "").unwrap();
    rig.asked();
    let stopped = std::thread::scope(|scope| {
        let running = scope.spawn(|| rig.generate(&[&three, &two]).unwrap());
        while !rig.path("maker/requests").exists() {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(rig.generate(&[&one]).unwrap_err().kind, ErrorKind::ReadOnly);
        stems::cancel_stems();
        running.join().unwrap()
    });
    assert_eq!((stopped.tracks.ready, stopped.tracks.stopped, stopped.sticks.len()), (1, true, 0));
    std::fs::remove_file(rig.path("maker/hang")).unwrap();
    rig.asked();
    rig.answer("stick", &[line(0, "done", ""), line(1, "done", ""), end.clone()]);
    rig.export("B", &[&one]);
    let mut expected = [id_on(&rig.path("B"), &one), id_on(&rig.path("B"), &three)];
    expected.sort_unstable();
    let mut made: Vec<u32> = serde_json::from_value(rig.asked()[0]["make"].clone()).unwrap();
    made.sort_unstable();
    assert_eq!(made, expected);

    // The stem bank for LINK is one more place the stems go to, the whole of
    // it brought in line with the marked tracks, each by its own id in the
    // library, which is what a player knows it by over LINK, and with the
    // analysis file a player gets its waveform from. A run counts its own
    // tracks only.
    std::env::remove_var("RBXPORT_LINK_STEMS");
    std::env::set_var("RBXPORT_LINK_STEMS_DIR", rig.path("bank"));
    let in_bank = |request: &Value| -> Vec<(String, PathBuf)> {
        assert_eq!(request["link"], json!(rig.path("bank")));
        let tracks = request["tracks"].as_array().unwrap();
        tracks.iter().map(|t| (t["id"].to_string(), PathBuf::from(t["source"].as_str().unwrap()))).collect()
    };
    let track = |id: &str, file: &str| (id.to_owned(), rig.path(file));
    fixture::set_analysis_path(&rig.library, 2, "/PIONEER/USBANLZ/P001/ANLZ0000.DAT").unwrap();
    rig.answer("store", &[line(0, "ready", ""), end.clone()]);
    rig.answer("stick", &[line(0, "done", ""), end.clone()]);
    rig.answer("link", &[line(0, "ready", ""), line(1, "start", ""), line(1, "done", ""), line(2, "done", ""), end]);
    let done = rig.generate(&[&two]).unwrap();
    assert_eq!(done.sticks.iter().map(|s| (s.name.as_str(), s.report.ready, s.report.made)).collect::<Vec<_>>(), [("B", 1, 1), ("LINK", 1, 1)]);
    let asked = rig.asked();
    assert_eq!(asked.len(), 3, "{asked:?}");
    assert_eq!(in_bank(&asked[2]), [track(&one, "1.mp3"), track(&two, "2.mp3"), track(&three, "3.mp3")]);
    let analyses: Vec<&Value> = asked[2]["tracks"].as_array().unwrap().iter().map(|t| &t["analysis"]).collect();
    assert_eq!(analyses, [&Value::Null, &json!(rig.library.share_root.join("PIONEER/USBANLZ/P001/ANLZ0000.EXT")), &Value::Null]);
    rig.answer("stick", &[json!({ "state": "end", "removed": 1 })]);
    rig.answer("link", &[line(0, "failed", "missing"), line(1, "ready", ""), json!({ "state": "end", "removed": 1 })]);
    // The first track's disk is unplugged meanwhile. It is asked for all the
    // same: left out, it would lose its stems.
    std::fs::rename(rig.path("1.mp3"), rig.path("unplugged")).unwrap();
    let removed = run(stems::remove_stems(rig.app.clone(), rig.app.state(), vec![two.clone()])).unwrap();
    assert_eq!(removed.iter().map(|s| (s.name.as_str(), s.report.removed)).collect::<Vec<_>>(), [("B", 1), ("LINK", 1)]);
    assert_eq!(in_bank(&rig.asked()[1]), [track(&one, "1.mp3"), track(&three, "3.mp3")]);
    std::fs::rename(rig.path("unplugged"), rig.path("1.mp3")).unwrap();

    // Without the stem maker, Generate Stems says so, and an export to a
    // stick with stems says they were left alone.
    std::env::set_var("RBXPORT_STEM_TOOL", rig.path("nothing here"));
    assert_eq!(rig.generate(&[&one]).unwrap_err().kind, ErrorKind::NotFound);
    assert!(rig.export("B", &[&one]).stems.unwrap().error.unwrap().contains("not installed"));
}
