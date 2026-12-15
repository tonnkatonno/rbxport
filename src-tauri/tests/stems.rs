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

/// Answers with the file named after the request's kind; to a request that
/// holds what a `hang` file beside it says (any request, when it is empty),
/// it goes on until its input closes, as the real one does.
const STEM_MAKER: &str = r#"#!/bin/sh
here=$(dirname "$0")
read -r request
printf '%s\n' "$request" >> "$here/requests"
case $request in *'"store"'*) kind=store ;; *'"link"'*) kind=link ;; *) kind=stick ;; esac
cat "$here/$kind"
[ -e "$here/hang" ] && case $request in *"$(cat "$here/hang")"*) cat > /dev/null; exit 130 ;; esac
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

    // A track a deck has played without stems gets them without being asked:
    // separated into the store and written to the stem bank, to no stick,
    // and never while a run someone asked for is going.
    let state = Arc::clone(&rig.app.state::<Arc<AppState>>());
    let heard: Arc<Mutex<Vec<Value>>> = Arc::default();
    let events: Arc<dyn Fn(&'static str, Value) + Send + Sync> = {
        let heard = Arc::clone(&heard);
        Arc::new(move |event, payload| {
            assert_eq!(event, "stems:auto");
            heard.lock().unwrap().push(payload);
        })
    };
    let played = |index: u32| stems::played(&state, Arc::clone(&events), 10_000 + index);
    let said = |count: usize| {
        for _ in 0..3000 {
            if heard.lock().unwrap().len() >= count {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let brief = |request: &Value| match (request.get("store"), request.get("link")) {
            (Some(files), _) => format!("store {files}"),
            (_, Some(_)) => format!("link {:?}", request["tracks"].as_array().unwrap().iter().map(|t| &t["id"]).collect::<Vec<_>>()),
            _ => "stick".to_owned(),
        };
        let heard: Vec<String> = heard.lock().unwrap().iter().map(|said| said["text"].to_string()).collect();
        panic!("the stems that make themselves said {heard:#?}, and the stem maker was asked {:#?}", rig.asked().iter().map(brief).collect::<Vec<_>>());
    };
    let words = |index: usize| heard.lock().unwrap()[index]["text"].as_str().unwrap().to_owned();
    let end = json!({ "state": "end", "removed": 0 });
    let made = [line(0, "start", ""), line(0, "done", ""), end.clone()];
    let ready = |count: usize| -> Vec<Value> {
        (0..count).map(|item| line(item, "ready", "")).chain([end.clone()]).collect()
    };
    let (four, five) = (track_id(4), track_id(5));

    rig.answer("store", &made);
    rig.answer("link", &[line(0, "ready", ""), line(1, "ready", ""), line(2, "done", ""), end.clone()]);
    played(4);
    said(2);
    assert_eq!(words(0), "Making stems for \"4\"");
    assert_eq!(words(1), "Stems ready for \"4\": its next load has them");
    assert_eq!(heard.lock().unwrap()[1]["failed"], false);
    let asked = rig.asked();
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert_eq!(asked[0], json!({ "store": [rig.path("4.mp3")] }));
    // The bank holds it with the marked tracks.
    assert_eq!(in_bank(&asked[1]), [track(&one, "1.mp3"), track(&three, "3.mp3"), track(&four, "4.mp3")]);
    // A stick is not given it: the export carries the stems of the marked tracks only.
    rig.answer("stick", &[end.clone()]);
    rig.export("A", &[&four]);
    assert_eq!(rig.asked(), [json!({ "stick": rig.path("A"), "make": [id_on(&rig.path("A"), &one)], "remove": [] })]);

    // Switched off, nothing happens.
    std::env::set_var("RBXPORT_AUTO_STEMS", "0");
    played(5);
    std::thread::sleep(Duration::from_millis(300));
    assert!(rig.asked().is_empty() && heard.lock().unwrap().len() == 2);
    std::env::remove_var("RBXPORT_AUTO_STEMS");

    // A track whose stems someone took off is let be: the one played after
    // it is made, and it is not.
    run(stems::remove_stems(rig.app.clone(), rig.app.state(), vec![five.clone()])).unwrap();
    rig.asked();
    rig.answer("link", &ready(3).into_iter().take(3).chain([line(3, "done", ""), end.clone()]).collect::<Vec<_>>());
    played(5);
    played(6);
    said(4);
    assert_eq!(words(3), "Stems ready for \"6\": its next load has them");
    let asked = rig.asked();
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert_eq!(asked[0], json!({ "store": [rig.path("6.mp3")] }));

    // One that cannot have stems is said so, not made, and is no trouble.
    rig.answer("store", &[line(0, "start", ""), line(0, "skipped", "rate"), end.clone()]);
    played(7);
    said(6);
    assert_eq!(words(5), "No stems for \"7\": not 44.1 kHz");
    assert_eq!(heard.lock().unwrap()[5]["failed"], false);
    assert_eq!(rig.asked(), [json!({ "store": [rig.path("7.mp3")] })]);

    // A run someone asked for goes first, and the track waits for it.
    // Only the request to separate that one track hangs, not a list of the bank that names it.
    let alone = |file: &str| format!("[\"{}\"]", rig.path(file).display());
    std::fs::write(rig.path("maker/hang"), alone("3.mp3")).unwrap();
    rig.answer("store", &[]);
    let manual = std::thread::scope(|scope| {
        let running = scope.spawn(|| rig.generate(&[&three]).unwrap());
        while !rig.path("maker/requests").exists() {
            std::thread::sleep(Duration::from_millis(10));
        }
        played(8);
        std::thread::sleep(Duration::from_millis(400));
        assert_eq!(rig.asked(), [json!({ "store": [rig.path("3.mp3")] })]);
        assert_eq!(heard.lock().unwrap().len(), 6);
        rig.answer("store", &made);
        rig.answer("link", &ready(5));
        stems::cancel_stems();
        running.join().unwrap()
    });
    assert!(manual.tracks.stopped);
    said(8);
    assert_eq!(words(7), "Stems ready for \"8\": its next load has them");
    let asked = rig.asked();
    assert_eq!(asked[0], json!({ "store": [rig.path("8.mp3")] }));
    assert_eq!(in_bank(&asked[1]).len(), 5, "{asked:?}");

    // And a run someone asks for takes over from one that makes stems on its
    // own, which has its turn again after it.
    // It is in the middle of that track: started it, not done.
    std::fs::write(rig.path("maker/hang"), alone("9.mp3")).unwrap();
    rig.answer("store", &[line(0, "start", "")]);
    played(9);
    while !rig.path("maker/requests").exists() {
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(300));
    std::fs::remove_file(rig.path("maker/hang")).unwrap();
    assert_eq!(rig.asked(), [json!({ "store": [rig.path("9.mp3")] })]);
    rig.answer("store", &[line(0, "start", ""), line(0, "ready", ""), end.clone()]);
    rig.answer("link", &ready(7));
    let manual = rig.generate(&[&track_id(20)]).unwrap();
    assert_eq!((manual.tracks.ready, manual.tracks.stopped), (1, false));
    said(11);
    assert_eq!(words(10), "Stems ready for \"9\": its next load has them");
    let asked = rig.asked();
    assert_eq!(asked[0], json!({ "store": [rig.path("20.mp3")] }));
    assert_eq!(asked[2], json!({ "store": [rig.path("9.mp3")] }), "{asked:?}");

    // One that failed is said so as trouble, and asked again at its next play.
    rig.answer("store", &[line(0, "start", ""), line(0, "failed", "error"), end.clone()]);
    played(10);
    said(13);
    assert_eq!(words(12), "No stems for \"10\": the stem maker could not do it");
    assert_eq!(heard.lock().unwrap()[12]["failed"], true);
    played(10);
    said(15);
    assert_eq!(rig.asked(), [json!({ "store": [rig.path("10.mp3")] }), json!({ "store": [rig.path("10.mp3")] })]);

    // Remove Stems takes a track's own stems off the bank as well, and the
    // track is let be from then on.
    let own = |track: &str| -> (bool, bool) {
        let file: Value = serde_json::from_slice(&std::fs::read(rig.path("backups/stems-auto.json")).unwrap()).unwrap();
        let library = file.as_object().unwrap().values().next().unwrap();
        let has = |kind: &str| library[kind].as_array().unwrap().iter().any(|id| id.to_string() == track);
        (has("made"), has("declined"))
    };
    assert_eq!(own("10004"), (true, false));
    rig.answer("link", &ready(6));
    run(stems::remove_stems(rig.app.clone(), rig.app.state(), vec![four.clone()])).unwrap();
    let asked = rig.asked();
    let bank = asked.iter().find(|request| request.get("link").is_some()).expect("the bank is brought in line");
    assert!(!in_bank(bank).contains(&track(&four, "4.mp3")), "{asked:?}");
    assert_eq!(own("10004"), (false, true));
    played(4);
    std::thread::sleep(Duration::from_millis(300));
    assert!(rig.asked().is_empty() && heard.lock().unwrap().len() == 15);

    // Without the stem maker, Generate Stems says so, and an export to a
    // stick with stems says they were left alone.
    std::env::set_var("RBXPORT_STEM_TOOL", rig.path("nothing here"));
    assert_eq!(rig.generate(&[&one]).unwrap_err().kind, ErrorKind::NotFound);
    assert!(rig.export("B", &[&one]).stems.unwrap().error.unwrap().contains("not installed"));
}
