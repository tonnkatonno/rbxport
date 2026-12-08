//! A small local API for another program on this machine: read the playlists, and add tracks to one.
//!
//! It exists so a companion app (the double-drop searcher) can put a track into the playlist being built in rbxport and
//! see it appear at once, with the library held open by rbxport rather than rekordbox. It is NOT part of the core
//! project: it lives in this fork only, and is off unless asked for.
//!
//! - `RBXPORT_API_PORT=<port>` turns it on. It listens on `127.0.0.1` only.
//! - Every request needs `Authorization: Bearer <token>`. The token is made at start and written to
//!   `RBXPORT_API_TOKEN_FILE` (default `<local data dir>/rbxport/api-token`), so a program that can read the user's
//!   files can use the API and a web page cannot: a custom header makes a browser ask first, and no CORS answer is given.
//!   The `Host` header must name this listener, which stops DNS-rebinding.
//! - Reading is always allowed. Writing needs `RBXPORT_API_WRITE=1` as well, because Library Protection (Preferences) is a
//!   choice only the interface sees. A write goes through the same path as the interface's own (`commands::edit`): the
//!   index refreshes, `library:changed` is emitted, and a player on LINK sees the change when it browses.
//!
//! Routes (JSON in and out):
//!
//! - `GET  /v1/status`: includes `features`, the optional parts of this API a client has to ask about first
//!   (`playlist_folders`: `POST /v1/playlists` takes `folder`; a build without it would ignore the field).
//! - `GET  /v1/playlists`: every playlist, folder and intelligent playlist, with its parent and track count.
//! - `GET  /v1/playlists/{id}`: one playlist with its tracks in order (`id`, `title`).
//! - `POST /v1/playlists/{id}/tracks` with `{"tracks": ["<content id>", ...], "allow_duplicates": false}`.
//! - `POST /v1/playlists` with `{"name": "...", "tracks": ["<content id>", ...]}`: a new top-level playlist holding the tracks in
//!   order, as one edit. Answers with its `id`. A name already taken is refused (409).
//!   `"allow_duplicates": true` keeps a track listed more than once.
//!   `"folder": "..."` puts it into that top-level folder instead, made by the same edit when there is none; the name then has
//!   to be free inside the folder (409), and a top-level playlist called like the folder is refused (409). The answer adds
//!   `folder` and `folder_id`.
//! - `DELETE /v1/playlists/{id}`: deletes one plain playlist (never a folder or an intelligent playlist), the same recorded edit as
//!   the interface's Delete Playlist, so Undo brings it back. Its tracks stay in the collection.
//! - `POST /v1/tracks/{id}/grid` with `{"edits": [{"kind": "tempo", "bpmX100": 17400, "anchorMs": 1294}, {"kind": "nudge", "ms": -180}]}`,
//!   1 to 8 edits applied in order to the whole grid, each one the GRID panel's own edit (so its Undo takes them back). Answers the grid's
//!   tempo and beat count after the last one. A locked track or a grid the edit does not fit is refused (409).
//! - `POST /v1/tracks/import` with `{"path": "D:/.../file.flac"}`: adds one audio file to the library (or finds it there) and answers its id.
//! - `GET  /v1/tracks/{id}/cues`: the track cues (memory and hot, hot ones with their letter).
//! - `POST /v1/tracks/{id}/hotcues` with `{"cues": [{"slot": "B", "ms": 88275}, ...]}`, slots A to H: adds hot cues. A slot that is
//!   already taken is skipped and reported, never replaced.
//! - `POST /v1/hotcues/arrange` with `{"tracks": [{"id": "123", "delete": ["A"], "move": [["B", "A"]]}, ...]}`, 1 to 500 tracks:
//!   deletes, then moves hot cues to free slots, in one write. Letters name the slots as they were; a move onto a taken slot is
//!   skipped and reported.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use tauri::{AppHandle, Manager};

use crate::next_window::PlaylistPlace;
use crate::state::AppState;

/// Names the port; the API is off without it.
pub const PORT_ENV: &str = "RBXPORT_API_PORT";
/// `1` lets the API change the library. Without it every write is refused.
pub const WRITE_ENV: &str = "RBXPORT_API_WRITE";
/// Where the token is written.
pub const TOKEN_FILE_ENV: &str = "RBXPORT_API_TOKEN_FILE";

/// What a client has to know about before it relies on it: see `GET /v1/status`.
const FEATURES: &[&str] = &["playlist_folders"];

const MAX_HEAD: usize = 16 * 1024;
const MAX_BODY: usize = 1024 * 1024;
const IO_TIMEOUT: Duration = Duration::from_secs(10);

/// Starts listening, on a thread of its own, when a port is asked for.
pub fn start(app: &AppHandle) {
    let Some(port) = std::env::var(PORT_ENV).ok().and_then(|v| v.parse::<u16>().ok()) else { return };
    let allow_write = std::env::var(WRITE_ENV).is_ok_and(|v| v == "1");
    let token = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
    let token_file = token_path();
    if let Err(e) = write_token(&token_file, &token) {
        tracing::error!(error = %e, file = %token_file.display(), "the local API's token could not be written; the API is off");
        return;
    }
    let listener = match TcpListener::bind(("127.0.0.1", port)) {
        Ok(listener) => listener,
        Err(e) => {
            tracing::error!(port, error = %e, "the local API could not open its port");
            return;
        }
    };
    tracing::info!(port, writes = allow_write, token_file = %token_file.display(), "local API listening on 127.0.0.1");
    let app = app.clone();
    let spawned = std::thread::Builder::new().name("local-api".into()).spawn(move || {
        for stream in listener.incoming().flatten() {
            let (app, token) = (app.clone(), token.clone());
            let _ = std::thread::Builder::new().name("local-api-conn".into()).spawn(move || {
                handle(stream, &app, &token, port, allow_write);
            });
        }
    });
    if let Err(e) = spawned {
        tracing::error!(error = %e, "the local API's thread could not start");
    }
}

fn token_path() -> std::path::PathBuf {
    if let Some(path) = std::env::var_os(TOKEN_FILE_ENV) {
        return path.into();
    }
    dirs::data_local_dir().unwrap_or_else(std::env::temp_dir).join("rbxport").join("api-token")
}

fn write_token(path: &std::path::Path, token: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, token)
}

// ---------------------------------------------------------------------------- HTTP

#[derive(Debug, PartialEq, Eq)]
struct Request {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }
}

/// Reads one request: the head up to the blank line, then `Content-Length` bytes.
fn read_request(stream: &mut impl Read) -> Result<Request, (u16, &'static str)> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 2048];
    let head_end = loop {
        if let Some(at) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            if at > MAX_HEAD {
                return Err((431, "request head too large"));
            }
            break at;
        }
        if buf.len() > MAX_HEAD {
            return Err((431, "request head too large"));
        }
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return Err((400, "incomplete request")),
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    };
    let (head, rest) = (&buf[..head_end], &buf[head_end + 4..]);
    let head = std::str::from_utf8(head).map_err(|_| (400, "request head is not UTF-8"))?;
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let (Some(method), Some(target)) = (first.next(), first.next()) else { return Err((400, "bad request line")) };
    let path = target.split('?').next().unwrap_or("").to_owned();
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(n, v)| (n.trim().to_ascii_lowercase(), v.trim().to_owned()))
        .collect();
    let length = headers
        .iter()
        .find(|(n, _)| n == "content-length")
        .map_or(Ok(0), |(_, v)| v.parse::<usize>())
        .map_err(|_| (400, "bad content-length"))?;
    if length > MAX_BODY {
        return Err((413, "body too large"));
    }
    let mut body = rest.to_vec();
    while body.len() < length {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return Err((400, "incomplete body")),
            Ok(n) => body.extend_from_slice(&chunk[..n]),
        }
    }
    body.truncate(length);
    Ok(Request { method: method.to_owned(), path, headers, body })
}

/// `Authorization: Bearer <token>`, compared without stopping at the first difference.
fn authorized(request: &Request, token: &str) -> bool {
    let Some(value) = request.header("authorization") else { return false };
    let Some(given) = value.strip_prefix("Bearer ") else { return false };
    let (a, b) = (given.as_bytes(), token.as_bytes());
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |diff, (x, y)| diff | (x ^ y)) == 0
}

/// The `Host` must name this listener (a rebinding page reaches it under its own name).
fn host_ok(request: &Request, port: u16) -> bool {
    request
        .header("host")
        .is_some_and(|h| h == format!("127.0.0.1:{port}") || h == format!("localhost:{port}"))
}

fn respond(stream: &mut TcpStream, status: u16, body: &Value) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        413 => "Payload Too Large",
        431 => "Request Header Fields Too Large",
        503 => "Service Unavailable",
        _ => "Internal Server Error",
    };
    let payload = serde_json::to_vec(body).unwrap_or_default();
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        payload.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(&payload);
    let _ = stream.flush();
}

fn handle(mut stream: TcpStream, app: &AppHandle, token: &str, port: u16, allow_write: bool) {
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
    let request = match read_request(&mut stream) {
        Ok(request) => request,
        Err((status, message)) => return respond(&mut stream, status, &json!({ "error": message })),
    };
    if !host_ok(&request, port) {
        return respond(&mut stream, 403, &json!({ "error": "wrong Host" }));
    }
    if !authorized(&request, token) {
        return respond(&mut stream, 401, &json!({ "error": "missing or wrong bearer token" }));
    }
    let (status, body) = route(&request, app, allow_write);
    respond(&mut stream, status, &body);
}

// ---------------------------------------------------------------------------- routes

type Reply = (u16, Value);

fn fail(status: u16, message: impl Into<String>) -> Reply {
    (status, json!({ "error": message.into() }))
}

fn route(request: &Request, app: &AppHandle, allow_write: bool) -> Reply {
    let segments: Vec<&str> = request.path.trim_matches('/').split('/').collect();
    let state = app.state::<Arc<AppState>>();
    match (request.method.as_str(), segments.as_slice()) {
        ("GET", ["v1", "status"]) => status(&state, allow_write),
        ("GET", ["v1", "playlists"]) => playlists(&state),
        ("GET", ["v1", "playlists", id]) => playlist(&state, id),
        ("POST", ["v1", "playlists", id, "tracks"]) => add_tracks(app, &state, id, &request.body, allow_write),
        ("POST", ["v1", "playlists"]) => create_playlist(app, &state, &request.body, allow_write),
        ("DELETE", ["v1", "playlists", id]) => delete_playlist(app, &state, id, allow_write),
        ("POST", ["v1", "tracks", "import"]) => import_track(app, &request.body, allow_write),
        ("GET", ["v1", "tracks", id, "cues"]) => track_cues(&state, id),
        ("POST", ["v1", "tracks", id, "grid"]) => edit_grid(app, &state, id, &request.body, allow_write),
        ("POST", ["v1", "tracks", id, "hotcues"]) => add_hot_cues(app, &state, id, &request.body, allow_write),
        ("POST", ["v1", "hotcues", "arrange"]) => arrange_hot_cues(app, &request.body, allow_write),
        (_, ["v1", ..]) => fail(404, "no such route, or the method is not allowed on it"),
        _ => fail(404, "no such route"),
    }
}

fn status(state: &AppState, allow_write: bool) -> Reply {
    let library = state.library().ok();
    (
        200,
        json!({
            "app": "rbxport",
            "version": env!("CARGO_PKG_VERSION"),
            "ready": library.is_some(),
            "tracks": library.as_ref().map(|l| l.len()),
            "playlists": library.as_ref().map(|l| l.playlists().ids.len()),
            "writes": allow_write,
            "features": FEATURES,
        }),
    )
}

fn kind_of(attribute: u8) -> &'static str {
    match attribute {
        rbl_index::ATTRIBUTE_FOLDER => "folder",
        rbl_index::ATTRIBUTE_SMART => "smart",
        _ => "playlist",
    }
}

fn playlists(state: &AppState) -> Reply {
    let Ok(library) = state.library() else { return fail(503, "the library has not finished loading yet") };
    let p = library.playlists();
    let list: Vec<Value> = (0..p.ids.len())
        .map(|i| {
            let parent = p.parent.get(i).and_then(|&x| p.ids.get(x as usize)).map(ToString::to_string);
            json!({
                "id": p.ids[i].to_string(),
                "name": p.names.get(i),
                "parent": parent,
                "kind": kind_of(p.attribute.get(i).copied().unwrap_or(0)),
                "tracks": p.members.get(i).map_or(0, Vec::len),
            })
        })
        .collect();
    (200, json!({ "playlists": list }))
}

fn find_playlist(p: &rbl_index::Playlists, id: &str) -> Option<usize> {
    let id: u64 = id.parse().ok()?;
    p.ids.iter().position(|&x| x == id)
}

fn playlist(state: &AppState, id: &str) -> Reply {
    let Ok(library) = state.library() else { return fail(503, "the library has not finished loading yet") };
    let p = library.playlists();
    let Some(i) = find_playlist(&p, id) else { return fail(404, "no such playlist") };
    let kind = kind_of(p.attribute.get(i).copied().unwrap_or(0));
    let tracks: Vec<Value> = p
        .members
        .get(i)
        .map(|rows| {
            rows.iter()
                .map(|&row| json!({ "id": library.ids[row as usize].to_string(), "title": library.title.get(row as usize) }))
                .collect()
        })
        .unwrap_or_default();
    (200, json!({ "id": id, "name": p.names.get(i), "kind": kind, "tracks": tracks }))
}

/// A content id out of the JSON a client sent: a string or a number.
fn content_id(value: &Value) -> Option<String> {
    match value {
        Value::String(s) if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) => Some(s.clone()),
        Value::Number(n) => n.as_u64().map(|n| n.to_string()),
        _ => None,
    }
}

/// `{"name": "...", "tracks": ["id", ...]}`: the new playlist name (trimmed, 1 to 200 characters) and its tracks, 1 to 500.
fn parse_new_playlist(body: &[u8]) -> Result<(String, Vec<String>), String> {
    let parsed: Value = serde_json::from_slice(body).map_err(|_| "the body is not JSON".to_owned())?;
    let name = parsed.get("name").and_then(Value::as_str).map(str::trim).unwrap_or_default();
    if name.is_empty() || name.chars().count() > 200 || name.chars().any(char::is_control) {
        return Err("\"name\" must be 1 to 200 characters, with no control characters".to_owned());
    }
    let wanted = parsed.get("tracks").and_then(Value::as_array).ok_or_else(|| "\"tracks\" must be a list".to_owned())?;
    let ids: Option<Vec<String>> = wanted.iter().map(content_id).collect();
    let ids = ids.ok_or_else(|| "every track must be a content id (digits)".to_owned())?;
    if ids.is_empty() || ids.len() > 500 {
        return Err("1 to 500 tracks".to_owned());
    }
    Ok((name.to_owned(), ids))
}

/// The optional `"folder"` of `POST /v1/playlists`: a top-level folder's name, as strict as a playlist name. Absent or null: none.
fn parse_folder(body: &[u8]) -> Result<Option<String>, String> {
    let parsed: Value = serde_json::from_slice(body).map_err(|_| "the body is not JSON".to_owned())?;
    match parsed.get("folder") {
        None | Some(Value::Null) => Ok(None),
        Some(value) => match value.as_str().map(str::trim) {
            Some(name) if !name.is_empty() && name.chars().count() <= 200 && !name.chars().any(char::is_control) => Ok(Some(name.to_owned())),
            _ => Err("\"folder\" must be 1 to 200 characters, with no control characters".to_owned()),
        },
    }
}

/// Where a new playlist called `name` may go: the top level, or the top-level folder `folder`. The library does not refuse a
/// second playlist with the same name, and a retried request would silently make a copy: that is refused here.
fn place_for(p: &rbl_index::Playlists, name: &str, folder: Option<&str>) -> Result<PlaylistPlace, String> {
    let parent_of = |i: usize| p.parent.get(i).and_then(|&x| p.ids.get(x as usize)).copied();
    let called = |i: usize, wanted: &str| p.names.get(i).trim().eq_ignore_ascii_case(wanted);
    let top_level = |wanted: &str| (0..p.ids.len()).filter(|&i| parent_of(i).is_none() && called(i, wanted)).collect::<Vec<_>>();
    let Some(folder) = folder else {
        return if top_level(name).is_empty() {
            Ok(PlaylistPlace::Root)
        } else {
            Err(format!("a top-level playlist called \"{name}\" already exists"))
        };
    };
    let found = top_level(folder);
    let Some(&f) = found.iter().find(|&&i| p.attribute.get(i).copied() == Some(rbl_index::ATTRIBUTE_FOLDER)) else {
        return if found.is_empty() {
            Ok(PlaylistPlace::NewFolder(folder.to_owned()))
        } else {
            Err(format!("\"{folder}\" is a top-level playlist, not a folder"))
        };
    };
    let id = p.ids[f];
    if (0..p.ids.len()).any(|i| parent_of(i) == Some(id) && called(i, name)) {
        return Err(format!("a playlist called \"{name}\" already exists in \"{folder}\""));
    }
    Ok(PlaylistPlace::Folder(id.to_string()))
}

fn create_playlist<R: tauri::Runtime>(app: &tauri::AppHandle<R>, state: &AppState, body: &[u8], allow_write: bool) -> Reply {
    if !allow_write {
        return fail(403, format!("writes are off; start rbxport with {WRITE_ENV}=1"));
    }
    let (name, ids) = match parse_new_playlist(body) {
        Ok(parsed) => parsed,
        Err(message) => return fail(400, message),
    };
    let folder = match parse_folder(body) {
        Ok(folder) => folder,
        Err(message) => return fail(400, message),
    };
    let allow_duplicates = serde_json::from_slice::<Value>(body).ok().and_then(|v| v.get("allow_duplicates").and_then(Value::as_bool)).unwrap_or(false);
    let Ok(library) = state.library() else { return fail(503, "the library has not finished loading yet") };
    let unknown: Vec<&String> = ids
        .iter()
        .filter(|t| t.parse::<u64>().ok().and_then(|n| library.row_of_id(n)).is_none())
        .collect();
    if !unknown.is_empty() {
        return (404, json!({ "error": "unknown track ids", "unknown": unknown }));
    }
    let place = match place_for(&library.playlists(), &name, folder.as_deref()) {
        Ok(place) => place,
        Err(message) => return fail(409, message),
    };
    let made = tauri::async_runtime::block_on(crate::next_window::create_playlist_made(
        app.clone(), app.state(), name.clone(), ids.clone(), allow_duplicates, place));
    match made {
        Ok((_generation, id, folder_id)) => {
            tracing::info!(playlist = %id, tracks = ids.len(), "local API created a playlist");
            let mut reply = json!({ "ok": true, "id": id, "name": name, "tracks": ids.len() });
            if let (Some(folder), Some(folder_id)) = (folder, folder_id) {
                reply["folder"] = folder.into();
                reply["folder_id"] = folder_id.into();
            }
            (200, reply)
        }
        Err(e) => (409, json!({ "error": e.message })),
    }
}

fn delete_playlist(app: &AppHandle, state: &AppState, id: &str, allow_write: bool) -> Reply {
    if !allow_write {
        return fail(403, format!("writes are off; start rbxport with {WRITE_ENV}=1"));
    }
    let Ok(library) = state.library() else { return fail(503, "the library has not finished loading yet") };
    let name = {
        let p = library.playlists();
        let Some(i) = find_playlist(&p, id) else { return fail(404, "no such playlist") };
        if kind_of(p.attribute.get(i).copied().unwrap_or(0)) != "playlist" {
            return fail(409, "only a plain playlist can be deleted here, not a folder or an intelligent playlist");
        }
        p.names.get(i).to_owned()
    };
    match tauri::async_runtime::block_on(crate::commands::delete_playlist(app.clone(), app.state(), id.to_owned())) {
        Ok(_) => {
            tracing::info!(playlist = id, "local API deleted a playlist");
            (200, json!({ "ok": true, "id": id, "name": name }))
        }
        Err(e) => (409, json!({ "error": e.message })),
    }
}

/// `{"edits": [...]}`: 1 to 8 grid edits in the GRID panel's own shape (`crate::grid::GridEdit`, `kind` in camelCase).
fn parse_grid_edits(body: &[u8]) -> Result<Vec<crate::grid::GridEdit>, String> {
    let parsed: Value = serde_json::from_slice(body).map_err(|_| "the body is not JSON".to_owned())?;
    let list = parsed.get("edits").cloned().ok_or_else(|| "\"edits\" must be a list".to_owned())?;
    let edits: Vec<crate::grid::GridEdit> =
        serde_json::from_value(list).map_err(|e| format!("each edit is a grid edit, such as {{\"kind\": \"nudge\", \"ms\": -180}}: {e}"))?;
    if edits.is_empty() || edits.len() > 8 {
        return Err("1 to 8 edits per request".to_owned());
    }
    Ok(edits)
}

fn edit_grid(app: &AppHandle, state: &AppState, id: &str, body: &[u8], allow_write: bool) -> Reply {
    if !allow_write {
        return fail(403, format!("writes are off; start rbxport with {WRITE_ENV}=1"));
    }
    let edits = match parse_grid_edits(body) {
        Ok(edits) => edits,
        Err(message) => return fail(400, message),
    };
    let Ok(library) = state.library() else { return fail(503, "the library has not finished loading yet") };
    if id.parse::<u64>().ok().and_then(|n| library.row_of_id(n)).is_none() {
        return fail(404, "no such track");
    }
    let mut last = None;
    for edit in edits {
        match tauri::async_runtime::block_on(crate::grid::grid_edit(
            app.clone(), app.state(), app.state(), app.state(), id.to_owned(), edit, None, None, None,
        )) {
            Ok(done) => last = Some(done),
            Err(e) => return (409, json!({ "error": e.message, "applied": last.is_some() })),
        }
    }
    let done = last.expect("at least one edit");
    tracing::info!(track = id, bpm_x100 = done.bpm_x100, beats = done.beats, "local API edited a grid");
    (200, json!({ "ok": true, "bpm_x100": done.bpm_x100, "beats": done.beats }))
}

/// `{"cues": [{"slot": "B", "ms": 88275}, ...]}`: hot cue letters A to H with positions in ms (up to 24 h), 1 to 16 of them.
fn parse_hot_cues(body: &[u8]) -> Result<Vec<(char, u32)>, String> {
    let parsed: Value = serde_json::from_slice(body).map_err(|_| "the body is not JSON".to_owned())?;
    let list = parsed.get("cues").and_then(Value::as_array).ok_or_else(|| "\"cues\" must be a list".to_owned())?;
    if list.is_empty() || list.len() > 16 {
        return Err("1 to 16 cues per request".to_owned());
    }
    list.iter()
        .map(|cue| {
            let slot = cue
                .get("slot")
                .and_then(Value::as_str)
                .filter(|s| s.chars().count() == 1)
                .and_then(|s| s.chars().next())
                .map(|c| c.to_ascii_uppercase())
                .filter(|c| ('A'..='H').contains(c))
                .ok_or_else(|| "each cue needs a \"slot\" from A to H".to_owned())?;
            let ms = cue
                .get("ms")
                .and_then(Value::as_u64)
                .filter(|&ms| ms <= 86_400_000)
                .and_then(|ms| u32::try_from(ms).ok())
                .ok_or_else(|| "each cue needs \"ms\", a whole number of milliseconds up to 24 hours".to_owned())?;
            Ok((slot, ms))
        })
        .collect()
}

fn add_hot_cues(app: &AppHandle, state: &AppState, id: &str, body: &[u8], allow_write: bool) -> Reply {
    if !allow_write {
        return fail(403, format!("writes are off; start rbxport with {WRITE_ENV}=1"));
    }
    let wanted = match parse_hot_cues(body) {
        Ok(wanted) => wanted,
        Err(message) => return fail(400, message),
    };
    let Ok(library) = state.library() else { return fail(503, "the library has not finished loading yet") };
    if id.parse::<u64>().ok().and_then(|n| library.row_of_id(n)).is_none() {
        return fail(404, "no such track");
    }
    match tauri::async_runtime::block_on(crate::cues::add_hot_cues(app.clone(), id.to_owned(), wanted)) {
        Ok(done) => {
            tracing::info!(track = id, added = done.added.len(), skipped = done.skipped.len(), "local API added hot cues");
            let added: Vec<Value> = done.added.iter().map(|(slot, ms, cue)| json!({ "slot": slot.to_string(), "ms": ms, "id": cue })).collect();
            let skipped: Vec<Value> = done.skipped.iter().map(|(slot, why)| json!({ "slot": slot.to_string(), "reason": why })).collect();
            (200, json!({ "ok": true, "added": added, "skipped": skipped }))
        }
        Err(e) => (409, json!({ "error": e.message })),
    }
}

fn hot_letter(v: &Value) -> Option<char> {
    let mut chars = v.as_str()?.chars();
    let c = chars.next()?.to_ascii_uppercase();
    (chars.next().is_none() && ('A'..='H').contains(&c)).then_some(c)
}

/// `{"tracks": [{"id": "123", "delete": ["A"], "move": [["B", "A"], ["C", "B"]]}, ...]}`, 1 to 500 tracks.
fn parse_arrangements(body: &[u8]) -> Result<Vec<crate::cues::Arrangement>, String> {
    let parsed: Value = serde_json::from_slice(body).map_err(|_| "the body is not JSON".to_owned())?;
    let list = parsed.get("tracks").and_then(Value::as_array).ok_or_else(|| "\"tracks\" must be a list".to_owned())?;
    if list.is_empty() || list.len() > 500 {
        return Err("1 to 500 tracks per request".to_owned());
    }
    list.iter()
        .map(|t| {
            let track = t.get("id").and_then(content_id).ok_or_else(|| "each track needs an \"id\" (digits)".to_owned())?;
            let delete = match t.get("delete").and_then(Value::as_array) {
                None => Vec::new(),
                Some(l) => l.iter().map(|v| hot_letter(v).ok_or_else(|| "\"delete\" holds letters A to H".to_owned())).collect::<Result<_, _>>()?,
            };
            let moves = match t.get("move").and_then(Value::as_array) {
                None => Vec::new(),
                Some(l) => l
                    .iter()
                    .map(|m| match m.as_array().map(Vec::as_slice) {
                        Some([from, to]) => hot_letter(from).zip(hot_letter(to)).ok_or_else(|| "a move is two letters A to H".to_owned()),
                        _ => Err("each move is [\"from\", \"to\"]".to_owned()),
                    })
                    .collect::<Result<_, _>>()?,
            };
            Ok(crate::cues::Arrangement { track, delete, moves })
        })
        .collect()
}

fn arrange_hot_cues(app: &AppHandle, body: &[u8], allow_write: bool) -> Reply {
    if !allow_write {
        return fail(403, format!("writes are off; start rbxport with {WRITE_ENV}=1"));
    }
    let plans = match parse_arrangements(body) {
        Ok(plans) => plans,
        Err(message) => return fail(400, message),
    };
    match tauri::async_runtime::block_on(crate::cues::arrange_hot_cues(app.clone(), plans)) {
        Ok(done) => {
            let changed = done.iter().filter(|o| !o.deleted.is_empty() || !o.moved.is_empty()).count();
            tracing::info!(tracks = done.len(), changed, "local API rearranged hot cues");
            let tracks: Vec<Value> = done
                .iter()
                .map(|o| {
                    json!({
                        "id": o.track,
                        "deleted": o.deleted.iter().map(char::to_string).collect::<Vec<_>>(),
                        "moved": o.moved.iter().map(|(f, t)| [f.to_string(), t.to_string()]).collect::<Vec<_>>(),
                        "skipped": o.skipped,
                    })
                })
                .collect();
            (200, json!({ "ok": true, "tracks": tracks }))
        }
        Err(e) => (409, json!({ "error": e.message })),
    }
}

/// `{"path": "..."}`: one existing audio file, by absolute path (no folder: a folder would import everything under it).
fn parse_import(body: &[u8]) -> Result<std::path::PathBuf, String> {
    let parsed: Value = serde_json::from_slice(body).map_err(|_| "the body is not JSON".to_owned())?;
    let path = parsed.get("path").and_then(Value::as_str).map(str::trim).unwrap_or_default();
    let path = std::path::PathBuf::from(path);
    if !path.is_absolute() {
        return Err("\"path\" must be an absolute file path".to_owned());
    }
    Ok(path)
}

fn import_track(app: &AppHandle, body: &[u8], allow_write: bool) -> Reply {
    if !allow_write {
        return fail(403, format!("writes are off; start rbxport with {WRITE_ENV}=1"));
    }
    let path = match parse_import(body) {
        Ok(path) => path,
        Err(message) => return fail(400, message),
    };
    if !path.is_file() {
        return fail(404, "no such file (one audio file, not a folder)");
    }
    let wanted = path.to_string_lossy().into_owned();
    match tauri::async_runtime::block_on(crate::commands::import_files(app.clone(), app.state(), vec![wanted])) {
        Ok(report) => {
            if let Some(t) = report.tracks.first() {
                tracing::info!(track = %t.id, "local API imported a file");
                (200, json!({ "ok": true, "id": t.id, "added": true }))
            } else if let Some(t) = report.existing.first() {
                (200, json!({ "ok": true, "id": t.id, "added": false }))
            } else {
                fail(409, report.skipped.first().cloned().unwrap_or_else(|| "the file was not imported".to_owned()))
            }
        }
        Err(e) => (409, json!({ "error": e.message })),
    }
}

fn track_cues(state: &AppState, id: &str) -> Reply {
    let Ok(library) = state.library() else { return fail(503, "the library has not finished loading yet") };
    let Some(row) = id.parse::<u64>().ok().and_then(|n| library.row_of_id(n)) else { return fail(404, "no such track") };
    let cues: Vec<Value> = library
        .cues_of(row)
        .iter()
        .map(|c| json!({ "kind": c.kind, "slot": c.hot_letter().map(|l| l.to_string()), "ms": c.position_ms, "loop_out_ms": c.out_ms }))
        .collect();
    (200, json!({ "track": id, "cues": cues }))
}

fn add_tracks(app: &AppHandle, state: &AppState, id: &str, body: &[u8], allow_write: bool) -> Reply {
    if !allow_write {
        return fail(403, format!("writes are off; start rbxport with {WRITE_ENV}=1"));
    }
    let Ok(parsed) = serde_json::from_slice::<Value>(body) else { return fail(400, "the body is not JSON") };
    let Some(wanted) = parsed.get("tracks").and_then(Value::as_array) else { return fail(400, "\"tracks\" must be a list") };
    let allow_duplicates = parsed.get("allow_duplicates").and_then(Value::as_bool).unwrap_or(false);
    let Some(ids): Option<Vec<String>> = wanted.iter().map(content_id).collect() else {
        return fail(400, "every track must be a content id (digits)");
    };
    if ids.is_empty() {
        return fail(400, "no tracks given");
    }
    let Ok(library) = state.library() else { return fail(503, "the library has not finished loading yet") };

    let (playlist_id, held) = {
        let p = library.playlists();
        let Some(i) = find_playlist(&p, id) else { return fail(404, "no such playlist") };
        if p.attribute.get(i).copied().unwrap_or(0) != 0 {
            return fail(409, "that is a folder or an intelligent playlist, not a plain playlist");
        }
        let held: std::collections::HashSet<u64> = p
            .members
            .get(i)
            .map(|rows| rows.iter().map(|&row| library.ids[row as usize]).collect())
            .unwrap_or_default();
        (p.ids[i].to_string(), held)
    };
    let unknown: Vec<&String> = ids
        .iter()
        .filter(|t| t.parse::<u64>().ok().and_then(|n| library.row_of_id(n)).is_none())
        .collect();
    if !unknown.is_empty() {
        return (404, json!({ "error": "unknown track ids", "unknown": unknown }));
    }
    let already: Vec<&String> = ids.iter().filter(|t| t.parse::<u64>().is_ok_and(|n| held.contains(&n))).collect();
    let to_add: Vec<String> = if allow_duplicates {
        ids.clone()
    } else {
        ids.iter().filter(|t| !already.contains(t)).cloned().collect()
    };
    if to_add.is_empty() {
        return (200, json!({ "ok": true, "added": 0, "already_in_playlist": already.len() }));
    }
    let added = to_add.len();
    match tauri::async_runtime::block_on(crate::commands::add_tracks_to_playlist(
        app.clone(),
        app.state(),
        playlist_id,
        to_add,
        Some(allow_duplicates),
        None,
    )) {
        Ok(generation) => {
            tracing::info!(playlist = id, added, "local API added tracks to a playlist");
            (200, json!({ "ok": true, "added": added, "already_in_playlist": already.len(), "generation": generation }))
        }
        Err(e) => (409, json!({ "error": e.message })),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn an_arrangement_request_names_tracks_and_letters() {
        let got = parse_arrangements(br#"{"tracks": [{"id": "12", "delete": ["a"], "move": [["B", "A"], ["C", "B"]]}, {"id": 7}]}"#).unwrap();
        assert_eq!(got[0].track, "12");
        assert_eq!(got[0].delete, vec!['A']);
        assert_eq!(got[0].moves, vec![('B', 'A'), ('C', 'B')]);
        assert!(got[1].delete.is_empty() && got[1].moves.is_empty());
        for bad in [&br#"{"tracks": []}"#[..], br#"{"tracks": [{"id": "x"}]}"#, br#"{"tracks": [{"id": "1", "move": [["B"]]}]}"#,
            br#"{"tracks": [{"id": "1", "delete": ["Z"]}]}"#] {
            assert!(parse_arrangements(bad).is_err(), "{}", String::from_utf8_lossy(bad));
        }
    }

    #[test]
    fn an_import_needs_an_absolute_path() {
        // What is absolute depends on the platform: a drive letter on Windows, a leading slash elsewhere.
        let absolute: &[u8] = if cfg!(windows) { br#"{"path": "C:/Music/x.flac"}"# } else { br#"{"path": "/music/x.flac"}"# };
        assert!(parse_import(absolute).is_ok());
        for bad in [&br#"{"path": "x.flac"}"#[..], br#"{"path": ""}"#, br#"{}"#, b"nope"] {
            assert!(parse_import(bad).is_err(), "{}", String::from_utf8_lossy(bad));
        }
    }

    #[test]
    fn a_new_playlist_needs_a_clean_name_and_tracks_that_are_content_ids() {
        let ok = parse_new_playlist(br#"{"name": "  Friday warm-up ", "tracks": ["12", 34]}"#).unwrap();
        assert_eq!(ok, ("Friday warm-up".to_owned(), vec!["12".to_owned(), "34".to_owned()]));
        for bad in [
            &br#"{"name": "", "tracks": ["1"]}"#[..],
            br#"{"name": "   ", "tracks": ["1"]}"#,
            br#"{"tracks": ["1"]}"#,
            br#"{"name": "a\u0007b", "tracks": ["1"]}"#,
            br#"{"name": "x", "tracks": []}"#,
            br#"{"name": "x", "tracks": ["1", "abc"]}"#,
            br#"{"name": "x"}"#,
            b"not json",
        ] {
            assert!(parse_new_playlist(bad).is_err(), "{}", String::from_utf8_lossy(bad));
        }
        let long = format!(r#"{{"name": "{}", "tracks": ["1"]}}"#, "x".repeat(201));
        assert!(parse_new_playlist(long.as_bytes()).is_err(), "over 200 characters");
        let many = format!(r#"{{"name": "x", "tracks": [{}]}}"#, vec!["1"; 501].join(","));
        assert!(parse_new_playlist(many.as_bytes()).is_err(), "over 500 tracks");
    }

    #[test]
    fn the_folder_of_a_new_playlist_is_optional_and_as_strict_as_a_name() {
        assert_eq!(parse_folder(br#"{"name": "x"}"#).unwrap(), None);
        assert_eq!(parse_folder(br#"{"folder": null}"#).unwrap(), None);
        assert_eq!(parse_folder(br#"{"folder": " Like him / her "}"#).unwrap(), Some("Like him / her".to_owned()));
        for bad in [&br#"{"folder": ""}"#[..], br#"{"folder": "  "}"#, br#"{"folder": 7}"#, br#"{"folder": "a\u0007b"}"#, b"not json"] {
            assert!(parse_folder(bad).is_err(), "{}", String::from_utf8_lossy(bad));
        }
    }

    /// A mock app over a fresh fixture library in a folder of its own: nothing here touches a real one.
    fn app_over_fixture() -> (tempfile::TempDir, tauri::App<tauri::test::MockRuntime>) {
        let dir = tempfile::tempdir().unwrap();
        let location = rbl_db::fixture::build(dir.path(), rbl_db::fixture::Shape::default()).unwrap();
        let db = rbl_db::Library::open(location.clone(), rbl_db::OpenMode::ReadOnly).unwrap();
        let (library, _) = rbl_index::load(&db).unwrap();
        let state = Arc::new(AppState::with_backups(dir.path().join("backups")));
        state.set_library(library, false, db.schema().db_version, 0, location);
        crate::backups::create(&state).unwrap();
        let app = tauri::test::mock_app();
        app.manage(state);
        (dir, app)
    }

    /// `(id, name, parent, kind)` of every node, from the route a client reads them with.
    fn tree(state: &AppState) -> Vec<(String, String, Option<String>, String)> {
        let (status, body) = playlists(state);
        assert_eq!(status, 200);
        body["playlists"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| (p["id"].as_str().unwrap().to_owned(), p["name"].as_str().unwrap().to_owned(),
                      p["parent"].as_str().map(ToOwned::to_owned), p["kind"].as_str().unwrap().to_owned()))
            .collect()
    }

    #[test]
    fn a_playlist_can_go_into_a_top_level_folder_made_on_the_way() {
        let (_dir, app) = app_over_fixture();
        let state = app.state::<Arc<AppState>>();
        let ids: Vec<String> = state.library().unwrap().ids.iter().take(3).map(ToString::to_string).collect();
        let create = |body: Value| create_playlist(app.handle(), &state, body.to_string().as_bytes(), true);

        let (status, reply) = create(json!({ "name": "Noisia", "folder": "Like him / her", "tracks": ids }));
        assert_eq!(status, 200, "{reply}");
        assert_eq!(reply["folder"], "Like him / her");
        let (folder, made) = (reply["folder_id"].as_str().unwrap().to_owned(), reply["id"].as_str().unwrap().to_owned());
        let nodes = tree(&state);
        assert!(nodes.contains(&(folder.clone(), "Like him / her".to_owned(), None, "folder".to_owned())), "{nodes:?}");
        assert!(nodes.contains(&(made.clone(), "Noisia".to_owned(), Some(folder.clone()), "playlist".to_owned())), "{nodes:?}");
        let (_, shown) = playlist(&state, &made);
        assert_eq!(shown["tracks"].as_array().unwrap().len(), 3);

        // The next artist goes into the same folder, found by its name whatever the case.
        let (status, reply) = create(json!({ "name": "Mefjus", "folder": "like him / HER", "tracks": ids }));
        assert_eq!(status, 200, "{reply}");
        assert_eq!(reply["folder_id"].as_str(), Some(folder.as_str()));
        assert_eq!(tree(&state).iter().filter(|n| n.3 == "folder").count(), 1);

        // A name taken inside the folder is refused; at the top level the same name is still free.
        let (status, reply) = create(json!({ "name": "noisia", "folder": "Like him / her", "tracks": ids }));
        assert_eq!(status, 409, "{reply}");
        let (status, reply) = create(json!({ "name": "Noisia", "tracks": ids }));
        assert_eq!(status, 200, "{reply}");
        assert!(reply.get("folder_id").is_none());

        // A top-level playlist with the folder's name is not a folder: nothing is written.
        let before = tree(&state).len();
        let (status, reply) = create(json!({ "name": "x", "folder": "Playlist 1", "tracks": ids }));
        assert_eq!(status, 409, "{reply}");
        assert_eq!(tree(&state).len(), before);

        // Without write permission nothing happens.
        let (status, _) = create_playlist(app.handle(), &state, br#"{"name": "y", "folder": "z", "tracks": ["1"]}"#, false);
        assert_eq!(status, 403);
        let (status, reply) = super::status(&state, true);
        assert_eq!(status, 200);
        assert_eq!(reply["features"], json!(["playlist_folders"]));
    }

    #[test]
    fn hot_cues_are_letters_a_to_h_at_a_position_in_milliseconds() {
        let ok = parse_hot_cues(br#"{"cues": [{"slot": "b", "ms": 88275}, {"slot": "F", "ms": 0}]}"#).unwrap();
        assert_eq!(ok, vec![('B', 88275), ('F', 0)], "a letter is read in either case");
        for bad in [
            &br#"{"cues": []}"#[..],
            br#"{"cues": [{"slot": "I", "ms": 1}]}"#,
            br#"{"cues": [{"slot": "BC", "ms": 1}]}"#,
            br#"{"cues": [{"slot": "B"}]}"#,
            br#"{"cues": [{"slot": "B", "ms": -5}]}"#,
            br#"{"cues": [{"slot": "B", "ms": 1.5}]}"#,
            br#"{"cues": [{"slot": "B", "ms": 86400001}]}"#,
            br#"{"cues": [{"slot": 2, "ms": 1}]}"#,
            br#"{"slots": []}"#,
            b"[]",
        ] {
            assert!(parse_hot_cues(bad).is_err(), "{}", String::from_utf8_lossy(bad));
        }
        let many = format!(r#"{{"cues": [{}]}}"#, vec![r#"{"slot": "A", "ms": 1}"#; 17].join(","));
        assert!(parse_hot_cues(many.as_bytes()).is_err(), "over 16 cues");
    }

    fn parse(text: &str) -> Result<Request, (u16, &'static str)> {
        read_request(&mut text.as_bytes())
    }

    #[test]
    fn a_request_is_read_with_its_headers_and_body() {
        let r = parse("POST /v1/playlists/7/tracks?x=1 HTTP/1.1\r\nHost: 127.0.0.1:9\r\nContent-Length: 5\r\nAuthorization: Bearer t\r\n\r\nhello")
            .unwrap();
        assert_eq!((r.method.as_str(), r.path.as_str()), ("POST", "/v1/playlists/7/tracks"));
        assert_eq!(r.body, b"hello");
        assert_eq!(r.header("host"), Some("127.0.0.1:9"));
        assert!(authorized(&r, "t"));
        assert!(!authorized(&r, "u"));
        assert!(!authorized(&r, "tt"));
    }

    #[test]
    fn a_missing_or_malformed_token_is_not_authorized() {
        let r = parse("GET /v1/status HTTP/1.1\r\nHost: localhost:9\r\n\r\n").unwrap();
        assert!(!authorized(&r, "t"));
        let r = parse("GET /v1/status HTTP/1.1\r\nAuthorization: Basic t\r\n\r\n").unwrap();
        assert!(!authorized(&r, "t"));
    }

    #[test]
    fn only_this_listeners_own_host_names_are_accepted() {
        let ok = |h: &str| host_ok(&parse(&format!("GET / HTTP/1.1\r\nHost: {h}\r\n\r\n")).unwrap(), 8721);
        assert!(ok("127.0.0.1:8721") && ok("localhost:8721"));
        assert!(!ok("evil.example:8721") && !ok("127.0.0.1:1") && !ok("rebind.attacker.com"));
        assert!(!host_ok(&parse("GET / HTTP/1.1\r\n\r\n").unwrap(), 8721));
    }

    #[test]
    fn oversized_and_truncated_requests_are_refused() {
        assert_eq!(parse("POST / HTTP/1.1\r\nContent-Length: 9999999\r\n\r\n").map(|_| ()).unwrap_err().0, 413);
        assert_eq!(parse("POST / HTTP/1.1\r\nContent-Length: 10\r\n\r\nshort").map(|_| ()).unwrap_err().0, 400);
        assert_eq!(parse("GET /").map(|_| ()).unwrap_err().0, 400);
        let big = format!("GET / HTTP/1.1\r\nX: {}\r\n\r\n", "a".repeat(MAX_HEAD + 10));
        assert_eq!(parse(&big).map(|_| ()).unwrap_err().0, 431);
    }

    #[test]
    fn grid_edits_are_the_grid_panels_own_and_one_to_eight_of_them() {
        let ok = parse_grid_edits(br#"{"edits": [{"kind": "tempo", "bpmX100": 17400, "anchorMs": 1294}, {"kind": "nudge", "ms": -180}]}"#).unwrap();
        assert_eq!(ok.len(), 2);
        assert!(parse_grid_edits(br#"{"edits": []}"#).is_err());
        assert!(parse_grid_edits(br#"{"edits": [{"kind": "warp", "ms": 1}]}"#).is_err());
        assert!(parse_grid_edits(br#"{"edits": [{"kind": "nudge"}]}"#).is_err());
        assert!(parse_grid_edits(b"nope").is_err());
    }

    #[test]
    fn a_content_id_is_digits_given_as_a_string_or_a_number() {
        assert_eq!(content_id(&json!("123")), Some("123".into()));
        assert_eq!(content_id(&json!(456)), Some("456".into()));
        for bad in [json!(""), json!("12a"), json!(-1), json!(1.5), json!(null), json!(["1"])] {
            assert_eq!(content_id(&bad), None, "{bad}");
        }
    }
}
