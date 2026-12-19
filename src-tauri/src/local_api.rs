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
//!   `folder` and `folder_id`. `"folder": ["extras", "Double Possibilities"]` is a path from the top (`playlist_folder_paths`):
//!   each folder inside the one before, the missing ones made by the same edit, and a top-level `extras` made first of the top
//!   level, above the user's own lists. A name can hold a slash, which is why a path is a list.
//! - `POST /v1/playlists/{id}/move` with `{"folder": ["extras"], "index": 0}` (`playlist_move`): moves a playlist, a folder or an
//!   intelligent playlist into that folder path (made when missing; `null` or no `folder`: the top level), at `index` among its
//!   children or at the end. Refused (409) into itself or below itself, and onto a node of the same name. The same recorded edit
//!   as the interface's Move Playlist, so Undo moves it back (a folder it made stays). Answers `id`, `name` and `folder_id`.
//! - `DELETE /v1/playlists/{id}`: deletes one plain playlist (never a folder or an intelligent playlist), the same recorded edit as
//!   the interface's Delete Playlist, so Undo brings it back. Its tracks stay in the collection.
//! - `POST /v1/tracks/{id}/grid` with `{"edits": [{"kind": "tempo", "bpmX100": 17400, "anchorMs": 1294}, {"kind": "nudge", "ms": -180}]}`,
//!   1 to 8 edits applied in order to the whole grid, each one the GRID panel's own edit (so its Undo takes them back). Answers the grid's
//!   tempo and beat count after the last one. A locked track or a grid the edit does not fit is refused (409).
//! - `POST /v1/tracks/import` with `{"path": "D:/.../file.flac"}`: adds one audio file to the library (or finds it there) and answers its id.
//! - `POST /v1/tracks/analyze` with `{"tracks": ["123", "456"]}` (`analyze`), 1 to 8 tracks: analyses them again, one after the other, with the
//!   Analysis Setting dialog's own choices, and answers once all are done. Optional: `"mode"` (`"rbxport"` or `"rekordbox"`), `"bpm_grid"`
//!   (true), `"key"` (false), `"high_precision"` (true), `"min_bpm"` (128), `"max_bpm"` (255): RBXport mode with a high precision BPM / Grid
//!   pass over 128 to 255 BPM and no key, unless told otherwise. The results replace the tracks' analysis files and the BPM on their rows, as the
//!   dialog's do, and the index is reloaded once at the end (`library:changed`); a locked track, or rekordbox running, is refused (409) and what was done before it is reported.
//! - `GET  /v1/tracks/{id}/cues`: the track cues (memory and hot, hot ones with their letter).
//! - `POST /v1/tracks/{id}/hotcues` with `{"cues": [{"slot": "B", "ms": 88275}, ...]}`, slots A to H: adds hot cues. A slot that is
//!   already taken is skipped and reported, never replaced.
//! - `POST /v1/hotcues/add` with `{"tracks": [{"id": "123", "cues": [{"slot": "B", "ms": 88275}, ...]}, ...]}` (`hotcues_add`), 1 to 500
//!   tracks with 1 to 16 cues each (4000 cues at most in all): the same as the route above for many tracks in one write, and not an
//!   entry of the Undo history. A taken slot is skipped and reported, never replaced; an unknown track is reported, not an error.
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
const FEATURES: &[&str] = &["playlist_folders", "playlist_folder_paths", "playlist_move", "hotcues_add", "analyze"];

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
        ("POST", ["v1", "playlists", id, "move"]) => move_playlist(app, &state, id, &request.body, allow_write),
        ("DELETE", ["v1", "playlists", id]) => delete_playlist(app, &state, id, allow_write),
        ("POST", ["v1", "tracks", "import"]) => import_track(app, &request.body, allow_write),
        ("POST", ["v1", "tracks", "analyze"]) => analyze_tracks(app, &state, &request.body, allow_write),
        ("GET", ["v1", "tracks", id, "cues"]) => track_cues(&state, id),
        ("POST", ["v1", "tracks", id, "grid"]) => edit_grid(app, &state, id, &request.body, allow_write),
        ("POST", ["v1", "tracks", id, "hotcues"]) => add_hot_cues(app, &state, id, &request.body, allow_write),
        ("POST", ["v1", "hotcues", "add"]) => add_hot_cues_batch(app, &request.body, allow_write),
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

/// Most levels of a folder path: deeper than this is a mistake, not a tree.
const MAX_FOLDER_DEPTH: usize = 6;

/// The folder a request names: a path from the top, one name per level.
#[derive(Debug, PartialEq, Eq)]
struct FolderArg {
    path: Vec<String>,
    /// Sent as one string rather than a list: the reply gives it back the same way.
    single: bool,
}

/// One folder name, as strict as a playlist name.
fn folder_name(value: &Value) -> Option<String> {
    let name = value.as_str()?.trim();
    (!name.is_empty() && name.chars().count() <= 200 && !name.chars().any(char::is_control)).then(|| name.to_owned())
}

/// The optional `"folder"` of `POST /v1/playlists` and of `.../move`: a top-level folder's name, or a list of names that is a path
/// from the top, each folder inside the one before (a name can hold a slash, so a path is not one string). Absent or null: none.
fn parse_folder(body: &[u8]) -> Result<Option<FolderArg>, String> {
    let parsed: Value = serde_json::from_slice(body).map_err(|_| "the body is not JSON".to_owned())?;
    let bad = || {
        format!("\"folder\" must be a folder name, or a list of 1 to {MAX_FOLDER_DEPTH} names, each 1 to 200 characters with no control characters")
    };
    match parsed.get("folder") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(names)) if (1..=MAX_FOLDER_DEPTH).contains(&names.len()) => {
            let path: Option<Vec<String>> = names.iter().map(folder_name).collect();
            path.map(|path| Some(FolderArg { path, single: false })).ok_or_else(bad)
        }
        Some(value) => folder_name(value).map(|name| Some(FolderArg { path: vec![name], single: true })).ok_or_else(bad),
    }
}

/// How far a folder path exists: the id of the deepest folder that does (`None`: the top level) and the names left to make below
/// it. Names match without regard to case, among the children of the folder before. A playlist where a folder is wanted is refused.
fn resolve_path(p: &rbl_index::Playlists, path: &[String]) -> Result<(Option<u64>, Vec<String>), String> {
    let parent_of = |i: usize| p.parent.get(i).and_then(|&x| p.ids.get(x as usize)).copied();
    let mut at: Option<u64> = None;
    for (depth, name) in path.iter().enumerate() {
        let found: Vec<usize> =
            (0..p.ids.len()).filter(|&i| parent_of(i) == at && p.names.get(i).trim().eq_ignore_ascii_case(name)).collect();
        if let Some(&i) = found.iter().find(|&&i| p.attribute.get(i).copied() == Some(rbl_index::ATTRIBUTE_FOLDER)) {
            at = Some(p.ids[i]);
        } else if found.is_empty() {
            return Ok((at, path[depth..].to_vec()));
        } else if depth == 0 {
            return Err(format!("\"{name}\" is a top-level playlist, not a folder"));
        } else {
            return Err(format!("\"{name}\" is a playlist, not a folder"));
        }
    }
    Ok((at, Vec::new()))
}

/// Where a new playlist called `name` may go: the top level, or the folder `folder` (a path from the top). The library does not
/// refuse a second playlist with the same name, and a retried request would silently make a copy: that is refused here.
fn place_for(p: &rbl_index::Playlists, name: &str, folder: Option<&[String]>) -> Result<PlaylistPlace, String> {
    let parent_of = |i: usize| p.parent.get(i).and_then(|&x| p.ids.get(x as usize)).copied();
    let called = |i: usize, wanted: &str| p.names.get(i).trim().eq_ignore_ascii_case(wanted);
    let Some(path) = folder else {
        return if (0..p.ids.len()).any(|i| parent_of(i).is_none() && called(i, name)) {
            Err(format!("a top-level playlist called \"{name}\" already exists"))
        } else {
            Ok(PlaylistPlace::Root)
        };
    };
    let (at, missing) = resolve_path(p, path)?;
    if !missing.is_empty() {
        return Ok(PlaylistPlace::NewFolders { under: at.map(|id| id.to_string()), names: missing });
    }
    let Some(id) = at else { return Ok(PlaylistPlace::Root) };
    if (0..p.ids.len()).any(|i| parent_of(i) == Some(id) && called(i, name)) {
        return Err(format!("a playlist called \"{name}\" already exists in \"{}\"", path.join(" / ")));
    }
    Ok(PlaylistPlace::Folder(id.to_string()))
}

/// Where the node `node` may be moved to: the top level, or the folder `folder` (a path from the top, made when missing). Into
/// itself or below itself is refused, and so is a place that already holds something of the same name (the library does not).
fn move_place_for(p: &rbl_index::Playlists, node: usize, folder: Option<&[String]>) -> Result<PlaylistPlace, String> {
    let parent_of = |i: usize| p.parent.get(i).and_then(|&x| p.ids.get(x as usize)).copied();
    let name = p.names.get(node).trim();
    let (at, missing) = match folder {
        Some(path) => resolve_path(p, path)?,
        None => (None, Vec::new()),
    };
    let mut above = at;
    while let Some(id) = above {
        if id == p.ids[node] {
            return Err("that would put a folder inside itself".to_owned());
        }
        above = p.index_of(id).and_then(parent_of);
    }
    if !missing.is_empty() {
        return Ok(PlaylistPlace::NewFolders { under: at.map(|id| id.to_string()), names: missing });
    }
    if (0..p.ids.len()).any(|i| i != node && parent_of(i) == at && p.names.get(i).trim().eq_ignore_ascii_case(name)) {
        return Err(format!("something called \"{name}\" is already there"));
    }
    Ok(at.map_or(PlaylistPlace::Root, |id| PlaylistPlace::Folder(id.to_string())))
}

/// The optional `"index"` of `.../move`: the place among the new parent's children. Absent or null: the end.
fn parse_index(body: &[u8]) -> Result<Option<usize>, String> {
    let parsed: Value = serde_json::from_slice(body).map_err(|_| "the body is not JSON".to_owned())?;
    match parsed.get("index") {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|&n| n <= 100_000)
            .map(Some)
            .ok_or_else(|| "\"index\" must be a whole number from 0 to 100000".to_owned()),
    }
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
    let place = match place_for(&library.playlists(), &name, folder.as_ref().map(|f| f.path.as_slice())) {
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
                reply["folder"] = if folder.single { folder.path[0].clone().into() } else { json!(folder.path) };
                reply["folder_id"] = folder_id.into();
            }
            (200, reply)
        }
        Err(e) => (409, json!({ "error": e.message })),
    }
}

/// `POST /v1/playlists/{id}/move`: a playlist, folder or intelligent playlist into a folder path (made when missing), or the top.
fn move_playlist<R: tauri::Runtime>(app: &tauri::AppHandle<R>, state: &AppState, id: &str, body: &[u8], allow_write: bool) -> Reply {
    if !allow_write {
        return fail(403, format!("writes are off; start rbxport with {WRITE_ENV}=1"));
    }
    let folder = match parse_folder(body) {
        Ok(folder) => folder,
        Err(message) => return fail(400, message),
    };
    let index = match parse_index(body) {
        Ok(index) => index,
        Err(message) => return fail(400, message),
    };
    let Ok(library) = state.library() else { return fail(503, "the library has not finished loading yet") };
    let (name, place) = {
        let p = library.playlists();
        let Some(node) = find_playlist(&p, id) else { return fail(404, "no such playlist") };
        match move_place_for(&p, node, folder.as_ref().map(|f| f.path.as_slice())) {
            Ok(place) => (p.names.get(node).to_owned(), place),
            Err(message) => return fail(409, message),
        }
    };
    match tauri::async_runtime::block_on(crate::commands::move_playlist_to(app.clone(), app.state(), id.to_owned(), place, index)) {
        Ok(folder_id) => {
            tracing::info!(playlist = id, ?folder_id, "local API moved a playlist");
            (200, json!({ "ok": true, "id": id, "name": name, "folder_id": folder_id }))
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

/// Most tracks one `analyze` request may name: each is seconds of decoding and analysis, and the reply waits for all of them.
const MAX_ANALYZE: usize = 8;

/// What `POST /v1/tracks/analyze` asks for: the tracks, the analysis mode and the Analysis Setting dialog's own choices.
struct AnalyzeRequest {
    tracks: Vec<String>,
    mode: &'static str,
    settings: crate::analysis::AnalysisSettings,
}

/// `{"tracks": ["123", ...], "mode": "rbxport", "bpm_grid": true, "key": false, "high_precision": true, "min_bpm": 128, "max_bpm": 255}`:
/// 1 to 8 tracks; everything but `tracks` is optional and defaults to the dialog as the searcher's "analyse again" button fills it (RBXport mode,
/// a high precision BPM / Grid pass over 128 to 255 BPM, no key). A field of the wrong type is refused, not ignored.
fn parse_analyze(body: &[u8]) -> Result<AnalyzeRequest, String> {
    let parsed: Value = serde_json::from_slice(body).map_err(|_| "the body is not JSON".to_owned())?;
    let list = parsed.get("tracks").and_then(Value::as_array).ok_or_else(|| "\"tracks\" must be a list".to_owned())?;
    if list.is_empty() || list.len() > MAX_ANALYZE {
        return Err(format!("1 to {MAX_ANALYZE} tracks per request"));
    }
    let tracks: Vec<String> = list.iter().map(|v| content_id(v).ok_or_else(|| "each track is a content id".to_owned())).collect::<Result<_, _>>()?;
    let mode = match parsed.get("mode") {
        None | Some(Value::Null) => "rbxport",
        Some(Value::String(m)) if m == "rbxport" => "rbxport",
        Some(Value::String(m)) if m == "rekordbox" => "rekordbox",
        Some(_) => return Err("\"mode\" is \"rbxport\" or \"rekordbox\"".to_owned()),
    };
    let flag = |name: &str, default: bool| -> Result<bool, String> {
        match parsed.get(name) {
            None | Some(Value::Null) => Ok(default),
            Some(Value::Bool(b)) => Ok(*b),
            Some(_) => Err(format!("\"{name}\" is true or false")),
        }
    };
    let number = |name: &str, default: f64| -> Result<f64, String> {
        match parsed.get(name) {
            None | Some(Value::Null) => Ok(default),
            Some(v) => v.as_f64().filter(|n| n.is_finite()).ok_or_else(|| format!("\"{name}\" is a number")),
        }
    };
    let settings = crate::analysis::AnalysisSettings {
        bpm_grid: flag("bpm_grid", true)?,
        key: flag("key", false)?,
        high_precision: flag("high_precision", true)?,
        min_bpm: number("min_bpm", 128.0)?,
        max_bpm: number("max_bpm", 255.0)?,
        ..Default::default()
    };
    if !settings.bpm_grid && !settings.key {
        return Err("choose \"bpm_grid\" or \"key\" to analyse".to_owned());
    }
    Ok(AnalyzeRequest { tracks, mode, settings })
}

/// The analysis command's own error, as an HTTP status: a bad choice is 400, a track that is gone 404, the rest (rekordbox running, a locked track) 409.
fn analyze_status(kind: crate::error::ErrorKind) -> u16 {
    match kind {
        crate::error::ErrorKind::Malformed => 400,
        crate::error::ErrorKind::NotFound => 404,
        _ => 409,
    }
}

/// The Analysis Setting dialog's job for 1 to 8 tracks, one after the other, as the interface's own command does it (the files go into the share tree,
/// the BPM onto the row, `analysis:changed` tells a deck showing the track to redraw its waveform and grid). Once they are done the index is reloaded
/// once, as the interface does when its analysis queue drains, so the table shows the new BPM (`library:changed`).
pub(crate) fn analyze_tracks<R: tauri::Runtime>(app: &tauri::AppHandle<R>, state: &AppState, body: &[u8], allow_write: bool) -> Reply {
    if !allow_write {
        return fail(403, format!("writes are off; start rbxport with {WRITE_ENV}=1"));
    }
    let request = match parse_analyze(body) {
        Ok(request) => request,
        Err(message) => return fail(400, message),
    };
    let Ok(library) = state.library() else { return fail(503, "the library has not finished loading yet") };
    if let Some(missing) = request.tracks.iter().find(|id| id.parse::<u64>().ok().and_then(|n| library.row_of_id(n)).is_none()) {
        return fail(404, format!("no such track: {missing}"));
    }
    let mut done = Vec::new();
    let mut refused: Option<(u16, String, String)> = None;
    for id in &request.tracks {
        match tauri::async_runtime::block_on(crate::analysis::analyse_track(
            app.clone(), app.state(), app.state(), id.clone(), Some(request.mode.to_owned()), Some(request.settings.clone()), None, None,
        )) {
            Ok(r) => done.push(json!({
                "id": r.track_id, "bpm_x100": r.bpm_x100, "beats": r.beats, "key": r.key, "duration_sec": r.duration_sec,
                "elapsed_ms": r.elapsed_ms, "analysis_path": r.analysis_path,
            })),
            Err(e) => {
                tracing::warn!(track = %id, error = %e.message, "local API analysis refused");
                refused = Some((analyze_status(e.kind), e.full_message(), id.clone()));
                break;
            }
        }
    }
    if !done.is_empty() {
        let everyone = Arc::clone(&app.state::<Arc<AppState>>());
        if let Err(e) = tauri::async_runtime::block_on(crate::commands::reload(app.clone(), everyone)) {
            tracing::warn!(error = %e.message, "the index did not reload after a local API analysis");
        }
    }
    if let Some((status, error, track)) = refused {
        return (status, json!({ "error": error, "track": track, "analysed": done }));
    }
    tracing::info!(tracks = done.len(), mode = request.mode, high_precision = request.settings.high_precision, "local API analysed tracks");
    (200, json!({ "ok": true, "analysed": done }))
}

/// `{"cues": [{"slot": "B", "ms": 88275}, ...]}`: hot cue letters A to H with positions in ms (up to 24 h), 1 to 16 of them.
fn parse_hot_cues(body: &[u8]) -> Result<Vec<(char, u32)>, String> {
    let parsed: Value = serde_json::from_slice(body).map_err(|_| "the body is not JSON".to_owned())?;
    hot_cue_list(parsed.get("cues"))
}

/// The `"cues"` list of one track: [`parse_hot_cues`] on its own, and each track of a batch.
fn hot_cue_list(list: Option<&Value>) -> Result<Vec<(char, u32)>, String> {
    let list = list.and_then(Value::as_array).ok_or_else(|| "\"cues\" must be a list".to_owned())?;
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

/// The most cues one batch request may add, over all its tracks: a request is one write on the library, so it stays short.
const MAX_BATCH_CUES: usize = 4000;

/// `{"tracks": [{"id": "123", "cues": [{"slot": "B", "ms": 88275}, ...]}, ...]}`, 1 to 500 tracks, each with the cues of [`parse_hot_cues`].
fn parse_hot_cue_batch(body: &[u8]) -> Result<Vec<crate::cues::HotCuePlan>, String> {
    let parsed: Value = serde_json::from_slice(body).map_err(|_| "the body is not JSON".to_owned())?;
    let list = parsed.get("tracks").and_then(Value::as_array).ok_or_else(|| "\"tracks\" must be a list".to_owned())?;
    if list.is_empty() || list.len() > 500 {
        return Err("1 to 500 tracks per request".to_owned());
    }
    let plans = list
        .iter()
        .map(|t| {
            let track = t.get("id").and_then(content_id).ok_or_else(|| "each track needs an \"id\" (digits)".to_owned())?;
            Ok(crate::cues::HotCuePlan { track, cues: hot_cue_list(t.get("cues"))? })
        })
        .collect::<Result<Vec<_>, String>>()?;
    if plans.iter().map(|p| p.cues.len()).sum::<usize>() > MAX_BATCH_CUES {
        return Err(format!("{MAX_BATCH_CUES} cues at most per request"));
    }
    Ok(plans)
}

fn add_hot_cues_batch<R: tauri::Runtime>(app: &tauri::AppHandle<R>, body: &[u8], allow_write: bool) -> Reply {
    if !allow_write {
        return fail(403, format!("writes are off; start rbxport with {WRITE_ENV}=1"));
    }
    let plans = match parse_hot_cue_batch(body) {
        Ok(plans) => plans,
        Err(message) => return fail(400, message),
    };
    match tauri::async_runtime::block_on(crate::cues::add_hot_cues_batch(app.clone(), plans)) {
        Ok(done) => {
            let added: usize = done.iter().map(|o| o.added.len()).sum();
            tracing::info!(tracks = done.len(), added, "local API added hot cues in a batch");
            let tracks: Vec<Value> = done
                .iter()
                .map(|o| {
                    json!({
                        "id": o.track,
                        "added": o.added.iter().map(|(slot, ms, cue)| json!({ "slot": slot.to_string(), "ms": ms, "id": cue })).collect::<Vec<_>>(),
                        "skipped": o.skipped.iter().map(|(slot, why)| json!({ "slot": slot.to_string(), "reason": why })).collect::<Vec<_>>(),
                    })
                })
                .collect();
            (200, json!({ "ok": true, "tracks": tracks }))
        }
        Err(e) => (409, json!({ "error": e.message })),
    }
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
        let one = |name: &str| Some(FolderArg { path: vec![name.to_owned()], single: true });
        assert_eq!(parse_folder(br#"{"folder": " Like him / her "}"#).unwrap(), one("Like him / her"));
        // A list is a path from the top, and a name in it can hold a slash.
        assert_eq!(
            parse_folder(br#"{"folder": [" extras ", "Like him / her"]}"#).unwrap(),
            Some(FolderArg { path: vec!["extras".to_owned(), "Like him / her".to_owned()], single: false })
        );
        let too_deep = format!(r#"{{"folder": [{}]}}"#, [r#""a""#; MAX_FOLDER_DEPTH + 1].join(","));
        for bad in [
            &br#"{"folder": ""}"#[..],
            br#"{"folder": "  "}"#,
            br#"{"folder": 7}"#,
            br#"{"folder": "a\u0007b"}"#,
            br#"{"folder": []}"#,
            br#"{"folder": ["a", ""]}"#,
            br#"{"folder": ["a", 7]}"#,
            br#"{"folder": {"a": 1}}"#,
            too_deep.as_bytes(),
            b"not json",
        ] {
            assert!(parse_folder(bad).is_err(), "{}", String::from_utf8_lossy(bad));
        }
    }

    #[test]
    fn the_place_of_a_move_is_an_index_or_the_end() {
        assert_eq!(parse_index(br"{}").unwrap(), None);
        assert_eq!(parse_index(br#"{"index": null}"#).unwrap(), None);
        assert_eq!(parse_index(br#"{"index": 0}"#).unwrap(), Some(0));
        for bad in [&br#"{"index": -1}"#[..], br#"{"index": 1.5}"#, br#"{"index": "0"}"#, br#"{"index": 100001}"#] {
            assert!(parse_index(bad).is_err(), "{}", String::from_utf8_lossy(bad));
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
        assert_eq!(reply["features"], json!(["playlist_folders", "playlist_folder_paths", "playlist_move", "hotcues_add", "analyze"]));
    }

    /// The names of the top level in the order the tree shows them.
    fn top_level(state: &AppState) -> Vec<String> {
        let library = state.library().unwrap();
        let p = library.playlists();
        let mut roots: Vec<(u32, usize)> = (0..p.ids.len()).filter(|&i| p.parent[i] == rbl_index::NO_ID).map(|i| (p.seq[i], i)).collect();
        roots.sort_unstable();
        roots.into_iter().map(|(_, i)| p.names.get(i).to_owned()).collect()
    }

    #[test]
    fn a_playlist_can_go_into_a_path_of_folders_with_extras_first_of_the_top_level() {
        let (_dir, app) = app_over_fixture();
        let state = app.state::<Arc<AppState>>();
        let ids: Vec<String> = state.library().unwrap().ids.iter().take(3).map(ToString::to_string).collect();
        let create = |body: Value| create_playlist(app.handle(), &state, body.to_string().as_bytes(), true);
        let before = top_level(&state);
        assert!(!before.is_empty() && !before.iter().any(|n| n == "extras"), "{before:?}");
        let folders_before = tree(&state).iter().filter(|n| n.3 == "folder").count();

        let (status, reply) = create(json!({ "name": "Rated GOOD", "folder": ["extras", "Double Possibilities"], "tracks": ids }));
        assert_eq!(status, 200, "{reply}");
        assert_eq!(reply["folder"], json!(["extras", "Double Possibilities"]));
        let inner = reply["folder_id"].as_str().unwrap().to_owned();
        // `extras` is made first of the top level, above what was there.
        let after = top_level(&state);
        assert_eq!(after[0], "extras", "{after:?}");
        assert_eq!(&after[1..], &before[..]);
        let nodes = tree(&state);
        let extras = nodes.iter().find(|n| n.1 == "extras").unwrap().clone();
        assert_eq!((extras.2.clone(), extras.3.as_str()), (None, "folder"));
        let made = nodes.iter().find(|n| n.0 == inner).unwrap();
        assert_eq!((made.1.as_str(), made.2.as_deref(), made.3.as_str()), ("Double Possibilities", Some(extras.0.as_str()), "folder"));

        // The next list goes into the same folders, found whatever the case, and nothing is made twice.
        let (status, reply) = create(json!({ "name": "Rated BAD", "folder": ["EXTRAS", "double possibilities"], "tracks": ids }));
        assert_eq!(status, 200, "{reply}");
        assert_eq!(reply["folder_id"].as_str(), Some(inner.as_str()));
        assert_eq!(tree(&state).iter().filter(|n| n.3 == "folder").count(), folders_before + 2);
        // A second folder inside `extras` leaves `extras` where it is.
        let (status, reply) = create(json!({ "name": "Noisia", "folder": ["extras", "Like him / her"], "tracks": ids }));
        assert_eq!(status, 200, "{reply}");
        assert_eq!(top_level(&state)[0], "extras");
        assert_eq!(tree(&state).iter().filter(|n| n.1 == "extras").count(), 1);

        // A name taken in it is refused; a playlist where a folder is wanted is not a folder; nothing is written.
        let written = tree(&state).len();
        let (status, _) = create(json!({ "name": "rated good", "folder": ["extras", "Double Possibilities"], "tracks": ids }));
        assert_eq!(status, 409);
        let (status, _) = create(json!({ "name": "x", "folder": ["Playlist 1", "inner"], "tracks": ids }));
        assert_eq!(status, 409);
        let (status, _) = create(json!({ "name": "x", "folder": ["extras", "Double Possibilities", "Rated GOOD"], "tracks": ids }));
        assert_eq!(status, 409);
        assert_eq!(tree(&state).len(), written);
        // The one-string form still means one top-level folder, and a string reply comes back as a string.
        let (status, reply) = create(json!({ "name": "y", "folder": "extras", "tracks": ids }));
        assert_eq!(status, 200, "{reply}");
        assert_eq!(reply["folder"], "extras");
        assert_eq!(top_level(&state)[0], "extras");
    }

    #[test]
    fn a_playlist_or_folder_can_be_moved_into_extras_and_back() {
        let (_dir, app) = app_over_fixture();
        let state = app.state::<Arc<AppState>>();
        let ids: Vec<String> = state.library().unwrap().ids.iter().take(3).map(ToString::to_string).collect();
        let create = |body: Value| create_playlist(app.handle(), &state, body.to_string().as_bytes(), true);
        let go = |id: &str, body: Value| move_playlist(app.handle(), &state, id, body.to_string().as_bytes(), true);
        let before = top_level(&state);

        let (_, reply) = create(json!({ "name": "Noisia", "folder": "Like him / her", "tracks": ids }));
        let (folder, list) = (reply["folder_id"].as_str().unwrap().to_owned(), reply["id"].as_str().unwrap().to_owned());
        let parent_of = |id: &str| tree(&state).into_iter().find(|n| n.0 == id).unwrap().2;

        // The folder goes into `extras`, which is made on the way and is first of the top level; its list goes with it.
        let (status, reply) = go(&folder, json!({ "folder": ["extras"] }));
        assert_eq!(status, 200, "{reply}");
        let extras = reply["folder_id"].as_str().unwrap().to_owned();
        assert_eq!(reply["name"], "Like him / her");
        assert_eq!(parent_of(&folder).as_deref(), Some(extras.as_str()));
        assert_eq!(parent_of(&list).as_deref(), Some(folder.as_str()));
        assert_eq!(top_level(&state)[0], "extras");
        assert_eq!(&top_level(&state)[1..], &before[..]);

        // A plain playlist goes in as well, into a folder made inside `extras`, at the front.
        let (_, reply) = create(json!({ "name": "Newest", "tracks": ids }));
        let newest = reply["id"].as_str().unwrap().to_owned();
        let (status, reply) = go(&newest, json!({ "folder": ["extras", "Auto"], "index": 0 }));
        assert_eq!(status, 200, "{reply}");
        assert_eq!(parent_of(&newest), reply["folder_id"].as_str().map(ToOwned::to_owned));
        assert_eq!(top_level(&state)[0], "extras", "extras is made once");
        assert_eq!(tree(&state).iter().filter(|n| n.1 == "extras").count(), 1);

        // Refused: into itself or below itself, onto a node of the same name, a node that is not there, a bad index.
        let (status, _) = go(&extras, json!({ "folder": ["extras", "Like him / her"] }));
        assert_eq!(status, 409, "below itself");
        let (status, _) = go(&extras, json!({ "folder": ["extras"] }));
        assert_eq!(status, 409, "into itself");
        let (_, reply) = create(json!({ "name": "noisia", "tracks": ids }));
        let twin = reply["id"].as_str().unwrap().to_owned();
        let (status, _) = go(&twin, json!({ "folder": ["extras", "Like him / her"] }));
        assert_eq!(status, 409, "the same name in the same folder, whatever the case");
        assert_eq!(parent_of(&twin), None, "and it stayed where it was");
        assert_eq!(go("999999", json!({ "folder": ["extras"] })).0, 404);
        assert_eq!(go(&newest, json!({ "folder": ["extras"], "index": -1 })).0, 400);
        assert_eq!(go(&newest, json!({ "folder": [] })).0, 400);
        assert_eq!(move_playlist(app.handle(), &state, &newest, br#"{"folder": ["extras"]}"#, false).0, 403);

        // Back to the top level, in front: no `folder` is the top.
        let (status, reply) = go(&folder, json!({ "index": 0 }));
        assert_eq!(status, 200, "{reply}");
        assert!(reply["folder_id"].is_null());
        assert_eq!(parent_of(&folder), None);
        assert_eq!(top_level(&state)[0], "Like him / her");

        // It is the interface's own Move Playlist, so Undo takes it back.
        tauri::async_runtime::block_on(crate::commands::undo_edit(app.handle().clone(), app.state())).unwrap();
        assert_eq!(parent_of(&folder).as_deref(), Some(extras.as_str()), "undone: back inside extras");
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

    #[test]
    fn a_batch_of_hot_cues_names_tracks_with_their_cues_and_is_capped() {
        let ok = parse_hot_cue_batch(br#"{"tracks": [{"id": "12", "cues": [{"slot": "a", "ms": 5}]}, {"id": 7, "cues": [{"slot": "F", "ms": 0}, {"slot": "B", "ms": 9}]}]}"#).unwrap();
        assert_eq!(ok.len(), 2);
        assert_eq!((ok[0].track.as_str(), ok[0].cues.clone()), ("12", vec![('A', 5)]));
        assert_eq!((ok[1].track.as_str(), ok[1].cues.clone()), ("7", vec![('F', 0), ('B', 9)]));
        for bad in [
            &br#"{"tracks": []}"#[..],
            br#"{"tracks": [{"cues": [{"slot": "A", "ms": 1}]}]}"#,
            br#"{"tracks": [{"id": "x1", "cues": [{"slot": "A", "ms": 1}]}]}"#,
            br#"{"tracks": [{"id": "1"}]}"#,
            br#"{"tracks": [{"id": "1", "cues": []}]}"#,
            br#"{"tracks": [{"id": "1", "cues": [{"slot": "Z", "ms": 1}]}]}"#,
            br#"{"cues": [{"slot": "A", "ms": 1}]}"#,
            b"[]",
        ] {
            assert!(parse_hot_cue_batch(bad).is_err(), "{}", String::from_utf8_lossy(bad));
        }
        let track = |id: usize, n: usize| format!(r#"{{"id": "{id}", "cues": [{}]}}"#, vec![r#"{"slot": "A", "ms": 1}"#; n].join(","));
        let body = |tracks: Vec<String>| format!(r#"{{"tracks": [{}]}}"#, tracks.join(","));
        assert!(parse_hot_cue_batch(body((1..=501).map(|i| track(i, 1)).collect()).as_bytes()).is_err(), "over 500 tracks");
        assert!(parse_hot_cue_batch(body((1..=250).map(|i| track(i, 16)).collect()).as_bytes()).is_ok(), "4000 cues");
        assert!(parse_hot_cue_batch(body((1..=251).map(|i| track(i, 16)).collect()).as_bytes()).is_err(), "over 4000 cues");
    }

    #[test]
    fn a_batch_that_waits_behind_another_write_still_fills_the_library_everybody_reads() {
        // A write that ends with a refresh (a deck recording its history, a play count) publishes a copy of the library, cue
        // table and all. A batch that had taken the library before that and filled it in after it filled the old copy: its cues
        // were in the database and missing from what a client read, until the app restarted.
        let (_dir, app) = app_over_fixture();
        let state = app.state::<Arc<AppState>>();
        let early = state.library().unwrap();
        let ids: Vec<String> = early.ids.iter().take(2).map(ToString::to_string).collect();
        let body = json!({ "tracks": [
            { "id": ids[0], "cues": [{ "slot": "A", "ms": 1000 }, { "slot": "E", "ms": 500 }] },
            { "id": ids[1], "cues": [{ "slot": "A", "ms": 2000 }] },
        ] })
        .to_string();
        let mut batch = None;
        state
            .write_then(
                |_| {
                    let handle = app.handle().clone();
                    batch = Some(std::thread::spawn(move || add_hot_cues_batch(&handle, body.as_bytes(), true)));
                    // Long enough for the batch to be waiting for the gate this write holds.
                    std::thread::sleep(std::time::Duration::from_millis(400));
                    Ok(())
                },
                |db, ()| state.refresh_metadata(db, &[], false).map(|_| ()),
            )
            .unwrap();
        let (status, reply) = batch.unwrap().join().unwrap();
        assert_eq!(status, 200, "{reply}");
        assert!(!Arc::ptr_eq(&early, &state.library().unwrap()), "the other write published a copy of the library");
        for (id, want) in [(&ids[0], 2), (&ids[1], 1)] {
            let (status, reply) = track_cues(&state, id);
            assert_eq!(status, 200);
            assert_eq!(reply["cues"].as_array().unwrap().len(), want, "{id}: what a client reads has the new cues");
        }
    }

    #[test]
    fn hot_cues_go_onto_many_tracks_in_one_write_and_a_taken_slot_is_never_replaced() {
        let (_dir, app) = app_over_fixture();
        let state = app.state::<Arc<AppState>>();
        let ids: Vec<String> = state.library().unwrap().ids.iter().take(2).map(ToString::to_string).collect();
        let add = |body: Value, allow: bool| add_hot_cues_batch(app.handle(), body.to_string().as_bytes(), allow);
        // Hot cues of a track as `(slot, ms)`, from the route a client reads them with.
        let hot = |id: &str| -> Vec<(String, u64)> {
            let (status, reply) = track_cues(&state, id);
            assert_eq!(status, 200);
            let mut got: Vec<(String, u64)> = reply["cues"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|c| Some((c["slot"].as_str()?.to_owned(), c["ms"].as_u64()?)))
                .collect();
            got.sort();
            got
        };
        let (first_before, second_before) = (hot(&ids[0]), hot(&ids[1]));
        assert!(first_before.is_empty() && second_before.is_empty(), "the fixture's first tracks have no hot cues");
        let history = |s: &AppState| s.edit_history.lock().undo.len();
        let undo_before = history(&state);

        let request = json!({ "tracks": [
            { "id": ids[0], "cues": [{ "slot": "A", "ms": 1000 }, { "slot": "B", "ms": 2000 }, { "slot": "b", "ms": 3000 }] },
            { "id": ids[1], "cues": [{ "slot": "E", "ms": 5000 }, { "slot": "F", "ms": 6000 }] },
            { "id": "999999999", "cues": [{ "slot": "A", "ms": 1 }] },
        ] });
        let (status, reply) = add(request.clone(), true);
        assert_eq!(status, 200, "{reply}");
        assert_eq!(reply["ok"], true);
        let tracks = reply["tracks"].as_array().unwrap();
        assert_eq!(tracks.len(), 3);
        let letters = |t: &Value, field: &str| -> Vec<String> { t[field].as_array().unwrap().iter().map(|c| c["slot"].as_str().unwrap().to_owned()).collect() };
        assert_eq!(letters(&tracks[0], "added"), ["A", "B"]);
        assert_eq!(tracks[0]["skipped"], json!([{ "slot": "B", "reason": "occupied" }]), "a letter asked for twice");
        assert_eq!(letters(&tracks[1], "added"), ["E", "F"]);
        assert_eq!(tracks[2]["added"], json!([]));
        assert_eq!(tracks[2]["skipped"], json!([{ "slot": "A", "reason": "no such track" }]));
        assert_eq!(hot(&ids[0]), [("A".to_owned(), 1000), ("B".to_owned(), 2000)]);
        assert_eq!(hot(&ids[1]), [("E".to_owned(), 5000), ("F".to_owned(), 6000)]);
        assert_eq!(history(&state), undo_before, "a batch is not an entry of the Undo history");

        // The same request again: every slot is taken, nothing moves.
        let (status, reply) = add(request, true);
        assert_eq!(status, 200, "{reply}");
        let tracks = reply["tracks"].as_array().unwrap();
        assert_eq!(tracks[0]["added"], json!([]));
        assert_eq!(tracks[1]["added"], json!([]));
        assert_eq!(tracks[1]["skipped"], json!([{ "slot": "E", "reason": "occupied" }, { "slot": "F", "reason": "occupied" }]));
        assert_eq!(hot(&ids[0]), [("A".to_owned(), 1000), ("B".to_owned(), 2000)]);

        // A track named twice in one request counts the first entry's letters as taken.
        let (status, reply) = add(json!({ "tracks": [
            { "id": ids[0], "cues": [{ "slot": "C", "ms": 7000 }] },
            { "id": ids[0], "cues": [{ "slot": "C", "ms": 8000 }, { "slot": "D", "ms": 9000 }] },
        ] }), true);
        assert_eq!(status, 200, "{reply}");
        assert_eq!(hot(&ids[0]), [("A".to_owned(), 1000), ("B".to_owned(), 2000), ("C".to_owned(), 7000), ("D".to_owned(), 9000)]);

        // Refused: no write permission, a body that is not a request.
        let (status, _) = add(json!({ "tracks": [{ "id": ids[1], "cues": [{ "slot": "H", "ms": 1 }] }] }), false);
        assert_eq!(status, 403);
        assert_eq!(hot(&ids[1]).len(), 2);
        let (status, _) = add_hot_cues_batch(app.handle(), br#"{"tracks": []}"#, true);
        assert_eq!(status, 400);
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
    fn an_analysis_request_names_one_to_eight_tracks_and_defaults_to_the_searchers_choices() {
        let ok = parse_analyze(br#"{"tracks": ["12", 7]}"#).unwrap();
        assert_eq!(ok.tracks, vec!["12".to_owned(), "7".to_owned()]);
        assert_eq!(ok.mode, "rbxport");
        let s = &ok.settings;
        assert_eq!((s.bpm_grid, s.key, s.high_precision, s.min_bpm, s.max_bpm), (true, false, true, 128.0, 255.0));
        let own = parse_analyze(br#"{"tracks": ["1"], "mode": "rekordbox", "bpm_grid": false, "key": true, "high_precision": false, "min_bpm": 70, "max_bpm": 180}"#).unwrap();
        assert_eq!(own.mode, "rekordbox");
        let s = &own.settings;
        assert_eq!((s.bpm_grid, s.key, s.high_precision, s.min_bpm, s.max_bpm), (false, true, false, 70.0, 180.0));
        for bad in [
            &br#"{"tracks": []}"#[..],
            br#"{"tracks": ["x1"]}"#,
            br#"{"tracks": [""]}"#,
            br#"{"tracks": [1.5]}"#,
            br#"{"track": "1"}"#,
            br#"{"tracks": ["1"], "mode": "fast"}"#,
            br#"{"tracks": ["1"], "mode": 3}"#,
            br#"{"tracks": ["1"], "key": "yes"}"#,
            br#"{"tracks": ["1"], "min_bpm": "128"}"#,
            br#"{"tracks": ["1"], "bpm_grid": false, "key": false}"#,
            b"[]",
            b"nope",
        ] {
            assert!(parse_analyze(bad).is_err(), "{}", String::from_utf8_lossy(bad));
        }
        let many = format!(r#"{{"tracks": [{}]}}"#, (1..=9).map(|i| format!("\"{i}\"")).collect::<Vec<_>>().join(","));
        assert!(parse_analyze(many.as_bytes()).is_err(), "over 8 tracks");
        assert!(parse_analyze(many.replace(",\"9\"", "").as_bytes()).is_ok(), "8 tracks");
    }

    #[test]
    fn an_analysis_is_refused_before_anything_is_decoded_when_writes_are_off_the_body_is_bad_or_a_track_is_unknown() {
        let (_dir, app) = app_over_fixture();
        let state = app.state::<Arc<AppState>>();
        let known = state.library().unwrap().ids.first().unwrap().to_string();
        let off = analyze_tracks(app.handle(), &state, format!(r#"{{"tracks": ["{known}"]}}"#).as_bytes(), false);
        assert_eq!(off.0, 403);
        let bad = analyze_tracks(app.handle(), &state, br#"{"tracks": []}"#, true);
        assert_eq!(bad.0, 400);
        let unknown = analyze_tracks(app.handle(), &state, format!(r#"{{"tracks": ["{known}", "999999999"]}}"#).as_bytes(), true);
        assert_eq!(unknown.0, 404);
        assert!(unknown.1["error"].as_str().unwrap().contains("999999999"));
        assert!(FEATURES.contains(&"analyze"), "a client asks the status before it relies on the route");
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
