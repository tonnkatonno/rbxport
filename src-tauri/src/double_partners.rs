//! Calculate 10 Best Double Possibilities and Calculate 10 Best Transition Possibilities: the track menu's questions to the
//! double-drop searcher.
//!
//! Fork only (not proposed for the core project). The searcher is the sister program that runs next to this one; it knows
//! which tracks of the library fit a given track as a double drop (key, BPM, energy, the pairs real sets played, and the
//! ear's percentage), and which fit best after it as the next track of a mix (the same gate, in its transition mode, with no
//! ear's percentage: that one is for two drops sounding together). The track menu asks it through [`double_partners`] and
//! [`transition_partners`] and shows what comes back. The tracks are looked up in this library: a partner the library does not
//! hold cannot be loaded onto a player, so it is counted and left out.
//!
//! A player asks the same questions through [`partner_ids`]: the `extras` folder of the player's PLAYLIST menu starts with two
//! lists for each deck that holds a track of ours, one of doubles and one of transitions (`rbl_link`'s catalog), and each list
//! is the answer, cut to the length the user chose. A user who wants two lists of doubles ([`Settings::two`]) has three: the
//! doubles picked by what the user chose, and the doubles picked by the other ([`Pick::other`]).
//!
//! These things are the user's to choose ([`Settings`], from Preferences): how long the lists are, whether the searcher's own
//! narrowing of the library (the part its REVIEW picks its pairs from) holds for them, what the best ones are picked by ([`Pick`]:
//! the ear's percentage, the pair score of the searcher's double bar, or any that fit), what the list is ordered by when it is
//! shown ([`Order`]), whether the menu shows the pair score as a column, and whether there are two lists of doubles instead of
//! one. The window sends them when it starts and whenever they change, as it does for [`crate::newest_first`], and the menu and
//! the players read them from here.
//!
//! The searcher is reached over the loopback with plain HTTP/1.0, written out below. It is one request to one program on
//! this computer; an HTTP client for it would be a dependency for the sake of a few lines.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::Duration;

use rbl_index::Library;
use serde::Serialize;
use serde_json::{json, Value};
use tauri::State;

use crate::commands::blocking;
use crate::dto::RowDto;
use crate::error::{AppError, AppResult, ErrorKind};
use crate::state::{rows_to_dto, AppState};

/// Where the searcher listens unless `RBXPORT_DOUBLE_SEARCHER` says otherwise.
const ADDRESS: &str = "127.0.0.1:8123";
const ADDRESS_VARIABLE: &str = "RBXPORT_DOUBLE_SEARCHER";
const ROUTE: &str = "/suggest/partners";

/// How long to wait for the searcher: to reach it, and then for its answer.
#[derive(Clone, Copy)]
struct Patience {
    connect: Duration,
    answer: Duration,
    /// How long the searcher may spend working out pair scores for the answer, in seconds. What it has not got to is finished in
    /// its own time, so the next answer has it.
    scoring: f64,
    /// Whether the answer is for a list that shows the score as a column (the track menu does, a player's list has no columns).
    column: bool,
}

/// The track menu of the window. A cold first answer can take a while; a menu that spins for longer is better off saying so.
const FOR_THE_MENU: Patience = Patience { connect: Duration::from_secs(2), answer: Duration::from_secs(45), scoring: 35.0, column: true };
/// A player's list. The player shows "loading" and gives up on its own, so a slow searcher is not waited for as long.
const FOR_A_PLAYER: Patience = Patience { connect: Duration::from_secs(1), answer: Duration::from_secs(8), scoring: 3.0, column: false };
/// How long to look for the searcher before the partner lists of a player are left out.
const LOOK_FOR: Duration = Duration::from_millis(200);
/// How many partners a list holds unless the user chose otherwise.
pub const DEFAULT_LIMIT: u32 = 10;
/// The most the searcher answers with.
pub const MAX_LIMIT: u32 = 50;
/// More than any answer to this question is; a program that sends more is not the searcher.
const MAX_REPLY: u64 = 4 * 1024 * 1024;
/// A list picked by the pair score is picked from the closest tracks by the ear's percentage, since a score is worked out for a pair at a
/// time: this many at the least, and this many times the length shown.
const SHORTLIST_MIN: u32 = 60;
const SHORTLIST_FACTOR: u32 = 3;

/// What the searcher is asked about a track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Which tracks fit it as a double drop, played together with it.
    Double,
    /// Which tracks fit best after it, as the next track of a mix.
    Transition,
}

/// What the best partners of a double are picked by. A transition has no such choice: the searcher's database order is the only one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Pick {
    /// The ear's percentage, with the taste the searcher's REVIEW tab sets.
    #[default]
    Ear,
    /// The pair score the searcher's double bar shows. Working a score out takes a few tenths of a second a pair, so the searcher
    /// scores the best few dozen by the ear and picks from those.
    Score,
    /// Any that fit: the searcher's gate has already left only the tracks whose key, tempo and energy do.
    Random,
}

impl Pick {
    /// What Preferences keep: `ear`, `score` or `random`; anything else is the default.
    pub fn parse(text: &str) -> Self {
        match text {
            "score" => Self::Score,
            "random" => Self::Random,
            _ => Self::Ear,
        }
    }

    /// What the second list of a user who wants two is picked by: the other of the ear's percentage and the score, so the two
    /// lists differ; after a random pick, the ear's percentage.
    pub fn other(self) -> Self {
        match self {
            Self::Ear => Self::Score,
            Self::Score | Self::Random => Self::Ear,
        }
    }

    /// The word a player's screen has for it, in the name of a list.
    pub fn word(self) -> &'static str {
        match self {
            Self::Ear => "ear",
            Self::Score => "score",
            Self::Random => "random",
        }
    }
}

/// What a list of doubles is ordered by when it is shown, after the best have been picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Order {
    /// The ear's percentage, highest first.
    #[default]
    Ear,
    /// The pair score, highest first.
    Score,
    /// As the searcher ranked them when it picked.
    Picked,
}

impl Order {
    /// What Preferences keep: `ear`, `score` or `picked`; anything else is the default.
    pub fn parse(text: &str) -> Self {
        match text {
            "score" => Self::Score,
            "picked" => Self::Picked,
            _ => Self::Ear,
        }
    }
}

/// What the user chose for the lists, in Preferences.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    /// How many partners a list holds, 1 to [`MAX_LIMIT`].
    pub length: u32,
    /// Whether the searcher's narrowing holds for the lists: its REVIEW picks its pairs from a part of the library the user
    /// ticked, and the partners then come from that part too. On unless the user turned it off.
    pub narrowed: bool,
    /// What the best doubles are picked by.
    pub pick: Pick,
    /// What a list of doubles is ordered by when it is shown.
    pub order: Order,
    /// Whether the track menu shows the pair score as a column, which has the searcher work the scores out.
    pub score: bool,
    /// Whether there are two lists of doubles: the one picked by `pick`, and the one picked by the other ([`Settings::second`]).
    pub two: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { length: DEFAULT_LIMIT, narrowed: true, pick: Pick::default(), order: Order::default(), score: true, two: false }
    }
}

impl Settings {
    /// The settings for what the window sent; a length out of range is the nearest one that is not. Picking, ordering and the score
    /// column are what they are until [`Settings::choosing`] says otherwise.
    pub fn new(length: u32, narrowed: bool) -> Self {
        Self { length: length.clamp(1, MAX_LIMIT), narrowed, ..Self::default() }
    }

    /// These settings with what the best are picked by, what the list is ordered by, and whether the score is a column.
    #[must_use]
    pub fn choosing(self, pick: Pick, order: Order, score: bool) -> Self {
        Self { pick, order, score, ..self }
    }

    /// These settings with two lists of doubles, or one.
    #[must_use]
    pub fn with_two(self, two: bool) -> Self {
        Self { two, ..self }
    }

    /// The settings of the second list of doubles: the same, but picked by the other of the ear's percentage and the score.
    #[must_use]
    pub fn second(self) -> Self {
        Self { pick: self.pick.other(), ..self }
    }

    /// Whether the answer needs the searcher to work pair scores out: a list that shows them, or one picked or ordered by them.
    fn wants_scores(self, column: bool) -> bool {
        self.pick == Pick::Score || self.order == Order::Score || (column && self.score)
    }
}

/// The lists' settings, as Preferences keep them. The window sends them when it starts and whenever they change. `pick`, `order`,
/// `score` and `two` come as text and flags, and a window that does not send them (an older one) leaves them as they were.
#[tauri::command]
#[allow(clippy::needless_pass_by_value, reason = "Tauri's State extractor is injected by value")]
pub fn set_double_settings(
    state: State<'_, Arc<AppState>>,
    length: u32,
    narrowed: bool,
    pick: Option<String>,
    order: Option<String>,
    score: Option<bool>,
    two: Option<bool>,
) {
    let mut settings = state.double_settings.lock();
    let chosen = Settings::new(length, narrowed)
        .choosing(
            pick.as_deref().map_or(settings.pick, Pick::parse),
            order.as_deref().map_or(settings.order, Order::parse),
            score.unwrap_or(settings.score),
        )
        .with_two(two.unwrap_or(settings.two));
    *settings = chosen;
}

impl Kind {
    /// The body of the request for `seed`. A double is what the searcher answers by default, so that request stays as short as it
    /// always was; a transition says so, and asks for the database order (the one its own NEXT list has), since the ear's
    /// percentage rates two drops sounding together and means nothing for a track that follows. The searcher narrows the
    /// candidates to its REVIEW's part of the library unless told not to, so only a request that does not want that says so.
    fn request(self, seed: &str, limit: u32, narrowed: bool) -> Value {
        let mut body = match self {
            Self::Double => json!({ "seed_id": seed, "limit": limit }),
            Self::Transition => json!({ "seed_id": seed, "limit": limit, "mode": "transition", "sort": "db" }),
        };
        if !narrowed {
            body["use_scope"] = json!(false);
        }
        body
    }

    /// [`Kind::request`] for `settings`: a double may also say what to pick the best by, and ask for the pair scores. `asked` is how
    /// many the searcher is asked for, `shown` how many the list shows, and only those get a score for the column. A request that
    /// wants none of it is the request it always was.
    fn ask(self, seed: &str, asked: u32, shown: u32, settings: Settings, patience: Patience) -> Value {
        let mut body = self.request(seed, asked, settings.narrowed);
        if self == Self::Double {
            match settings.pick {
                Pick::Ear => {}
                Pick::Score => {
                    body["pick"] = json!("score");
                    // By the length shown: the request is for more than that, to make up for a track the library lacks.
                    body["shortlist"] = json!(shown.saturating_mul(SHORTLIST_FACTOR).max(SHORTLIST_MIN));
                }
                Pick::Random => body["pick"] = json!("random"),
            }
            if settings.wants_scores(patience.column) {
                body["with_score"] = json!(true);
                body["score_top"] = json!(shown.max(1));
                body["score_budget"] = json!(patience.scoring);
            }
        }
        body
    }

    /// What the work is called in the log when it goes wrong.
    fn command(self) -> &'static str {
        match self {
            Self::Double => "double_partners",
            Self::Transition => "transition_partners",
        }
    }
}

/// One track the searcher names for a seed, as this library holds it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DoublePartner {
    /// The row the table draws, so a deck can load the track without asking for it again.
    pub row: RowDto,
    /// The ear's percentage for the pair, 0 to 100, when the searcher has one.
    pub fit: Option<f64>,
    /// The searcher's own score for the pair, 0 to 100: how close the key, tempo and energy are. Not the pair score.
    pub score: f64,
    /// The pair score the searcher's double bar shows, 0 to 100, when the searcher worked one out: a trained pair model and a pair
    /// it can score.
    pub pair_score: Option<f64>,
    /// Steps apart on the key wheel; the searcher sends it as a float.
    pub key_distance: Option<f64>,
    /// How far apart the tempos are, in percent.
    pub bpm_diff_pct: Option<f64>,
}

/// How much of the library the searcher drew the partners from, when it drew them from a part: the part its REVIEW is narrowed to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Narrowing {
    /// How many playlists and folders the narrowing names.
    pub playlists: u32,
    /// How many tracks fall inside them.
    pub tracks: u32,
}

/// What the searcher did about pair scores when it was asked for them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Scoring {
    /// Whether the searcher has a trained pair model at all; without one there is no score to show.
    pub model: bool,
    /// How many it had or worked out.
    pub scored: u32,
    /// How many it did not get to in the time it was given: it finishes them on its own, so asking again later has them.
    pub pending: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DoublePartners {
    /// The track the partners were asked for.
    pub seed: String,
    /// Best first.
    pub partners: Vec<DoublePartner>,
    /// Why there is nothing to offer, in the searcher's words: the seed has no key or no BPM.
    pub issue: Option<String>,
    /// The searcher is still working out which pairs real sets played, so the order may improve.
    pub pro_pending: bool,
    /// How many tracks the searcher named that this library does not hold.
    pub missing: u32,
    /// Set when the partners come from a part of the library only, the part the searcher's narrowing names.
    pub narrowing: Option<Narrowing>,
    /// Set when the searcher was asked for pair scores and answered what it did about them.
    pub scoring: Option<Scoring>,
}

/// The best double-drop partners of a track, from the searcher. `second` asks for the second of the two lists a user may have
/// (picked by the other of the ear's percentage and the score); a window that does not say asks for the first.
#[tauri::command]
pub async fn double_partners(
    state: State<'_, Arc<AppState>>,
    track_id: String,
    limit: Option<u32>,
    second: Option<bool>,
) -> AppResult<DoublePartners> {
    partners(&state, track_id, limit, Kind::Double, second.unwrap_or(false)).await
}

/// The best tracks to play after a track, from the searcher: Calculate 10 Best Transition Possibilities.
#[tauri::command]
pub async fn transition_partners(
    state: State<'_, Arc<AppState>>,
    track_id: String,
    limit: Option<u32>,
) -> AppResult<DoublePartners> {
    partners(&state, track_id, limit, Kind::Transition, false).await
}

async fn partners(
    state: &State<'_, Arc<AppState>>,
    track_id: String,
    limit: Option<u32>,
    kind: Kind,
    second: bool,
) -> AppResult<DoublePartners> {
    let library = state.library()?;
    let settings = *state.double_settings.lock();
    let settings = if second { settings.second() } else { settings };
    let limit = limit.unwrap_or(settings.length).clamp(1, MAX_LIMIT);
    blocking(kind.command(), move || find(&library, &address(), &track_id, limit, kind, settings)).await
}

/// The ids of the best partners of `seed` for a player's list: the library's own, best first, as many as `settings` say.
///
/// A player cannot be told why there is nothing to show, so a searcher that is not running, or cannot say, gives an empty
/// list and a line in the log.
pub fn partner_ids(library: &Library, seed: u32, kind: Kind, settings: Settings) -> Vec<u32> {
    partner_ids_at(library, &address(), seed, kind, settings)
}

fn partner_ids_at(library: &Library, address: &str, seed: u32, kind: Kind, settings: Settings) -> Vec<u32> {
    match find_within(library, address, &seed.to_string(), settings.length, kind, settings, FOR_A_PLAYER) {
        Ok(found) => found.partners.iter().filter_map(|partner| partner.row.id.parse().ok()).collect(),
        Err(error) => {
            tracing::warn!(seed, ?kind, error = %error.message, "the partner search could not answer a player");
            Vec::new()
        }
    }
}

/// Whether anything listens where the searcher does. The partner lists of a player are offered only then, so a player is
/// not given a list that opens empty.
pub fn listening() -> bool {
    listening_at(&address())
}

fn listening_at(address: &str) -> bool {
    address
        .to_socket_addrs()
        .ok()
        .and_then(|mut found| found.next())
        .is_some_and(|target| TcpStream::connect_timeout(&target, LOOK_FOR).is_ok())
}

fn address() -> String {
    std::env::var(ADDRESS_VARIABLE).ok().filter(|value| !value.trim().is_empty()).unwrap_or_else(|| ADDRESS.to_owned())
}

/// Asks the searcher at `address` for the best partners of `seed` and keeps the `limit` best that this library holds, in the order
/// `settings` say. `settings`: whether the searcher's narrowing holds for the candidates, what the best are picked and ordered by.
fn find(library: &Library, address: &str, seed: &str, limit: u32, kind: Kind, settings: Settings) -> AppResult<DoublePartners> {
    find_within(library, address, seed, limit, kind, settings, FOR_THE_MENU)
}

/// [`find`], waiting as long as `patience` says.
fn find_within(
    library: &Library,
    address: &str,
    seed: &str,
    limit: u32,
    kind: Kind,
    settings: Settings,
    patience: Patience,
) -> AppResult<DoublePartners> {
    if library.row_of(seed).is_none() {
        return Err(AppError::new(ErrorKind::NotFound, "That track is not in the library."));
    }
    // Asked for more than shown: a track the searcher names and this library lacks must not leave the list short.
    let asked = limit.saturating_mul(2).min(MAX_LIMIT);
    let (status, body) = post_json(address, ROUTE, &kind.ask(seed, asked, limit, settings, patience), patience)?;
    let reply: Value = serde_json::from_slice(&body).map_err(|_| unreadable())?;
    if status != 200 {
        return Err(refusal(status, &reply));
    }
    // A searcher from before the transition mode takes the request and answers it with doubles: those must not pass for
    // transitions. Every searcher that has the mode says which one it answered in.
    if kind == Kind::Transition && reply.get("mode").and_then(Value::as_str) != Some("transition") {
        return Err(AppError::new(
            ErrorKind::NotFound,
            "This version of Double Possibilities cannot look for transitions yet. Update it and try again.",
        ));
    }
    let mut found = partners_from_reply(library, seed, &reply);
    // The picked ones first, and only then the order they are shown in: ordering the longer list would pull in tracks the pick left out.
    found.partners.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
    if kind == Kind::Double {
        sort_partners(&mut found.partners, settings.order);
    }
    Ok(found)
}

/// Orders `partners` for showing, best first; those without the figure come last, in the order they had.
fn sort_partners(partners: &mut [DoublePartner], order: Order) {
    let figure = |partner: &DoublePartner| match order {
        Order::Ear => partner.fit,
        Order::Score => partner.pair_score,
        Order::Picked => None,
    };
    if order != Order::Picked {
        partners.sort_by(|a, b| match (figure(a), figure(b)) {
            (Some(x), Some(y)) => y.total_cmp(&x),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        });
    }
}

/// The searcher's candidates as rows of `library`, in the order it ranked them.
fn partners_from_reply(library: &Library, seed: &str, reply: &Value) -> DoublePartners {
    let mut partners: Vec<DoublePartner> = Vec::new();
    let mut missing = 0;
    let candidates = reply.get("candidates").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    for candidate in candidates {
        let Some(id) = candidate.get("id").and_then(Value::as_str) else { continue };
        if id == seed {
            continue;
        }
        let Some(row) = library.row_of(id) else {
            missing += 1;
            continue;
        };
        let Some(row) = rows_to_dto(library, &[row], partners.len()).into_iter().next() else { continue };
        partners.push(DoublePartner {
            row,
            fit: candidate.get("fit").and_then(Value::as_f64),
            pair_score: candidate.get("pair_score").and_then(Value::as_f64),
            score: candidate.get("score").and_then(Value::as_f64).unwrap_or(0.0),
            key_distance: candidate.get("key_distance").and_then(Value::as_f64),
            bpm_diff_pct: candidate.get("bpm_diff_pct").and_then(Value::as_f64),
        });
    }
    DoublePartners {
        seed: seed.to_owned(),
        partners,
        issue: reply.get("issue").and_then(Value::as_str).map(str::to_owned),
        pro_pending: reply.get("pro_pending").and_then(Value::as_bool).unwrap_or(false),
        missing,
        narrowing: narrowing_of(reply),
        scoring: scoring_of(reply),
    }
}

/// What the searcher says it did about the pair scores, when it was asked for them. A searcher from before the scores says nothing.
fn scoring_of(reply: &Value) -> Option<Scoring> {
    let scoring = reply.get("scoring").filter(|scoring| scoring.is_object())?;
    let count = |name: &str| scoring.get(name).and_then(Value::as_u64).map_or(0, |n| u32::try_from(n).unwrap_or(u32::MAX));
    Some(Scoring { model: scoring.get("model").and_then(Value::as_bool).unwrap_or(false), scored: count("scored"), pending: count("pending") })
}

/// The part of the library the searcher drew the partners from, when its reply says it drew them from a part. A searcher from
/// before the narrowing says nothing, which is the whole library.
fn narrowing_of(reply: &Value) -> Option<Narrowing> {
    let scope = reply.get("scope").filter(|scope| scope.is_object())?;
    let count = |name: &str| scope.get(name).and_then(Value::as_u64).map_or(0, |n| u32::try_from(n).unwrap_or(u32::MAX));
    Some(Narrowing { playlists: count("paths"), tracks: count("tracks") })
}

fn unreadable() -> AppError {
    AppError::new(ErrorKind::Malformed, "Double Possibilities sent an answer that could not be read.")
}

/// What the searcher said when it would not answer: its own reason, when it gave one.
fn refusal(status: u16, reply: &Value) -> AppError {
    // The framework's own answer for a route the program does not have: an older searcher, which has no partner search yet.
    if status == 404 && reply.get("detail").and_then(Value::as_str) == Some("Not Found") {
        return AppError::new(
            ErrorKind::NotFound,
            "This version of Double Possibilities cannot look for partners yet. Update it and try again.",
        );
    }
    let reason = match reply.get("detail") {
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
        None => format!("it answered with status {status}"),
    };
    let kind = if status == 404 { ErrorKind::NotFound } else { ErrorKind::Malformed };
    AppError::new(kind, format!("Double Possibilities cannot answer: {reason}"))
}

/// One POST of `body` as JSON to `route` of the searcher, as its status and body.
fn post_json(address: &str, route: &str, body: &Value, patience: Patience) -> AppResult<(u16, Vec<u8>)> {
    let down = || {
        AppError::new(
            ErrorKind::NotFound,
            format!("Double Possibilities is not running: nothing answers at {address}. Start it and try again."),
        )
    };
    let target: SocketAddr = address.to_socket_addrs().ok().and_then(|mut found| found.next()).ok_or_else(down)?;
    let mut stream = TcpStream::connect_timeout(&target, patience.connect).map_err(|_| down())?;
    let silent = |_| AppError::new(ErrorKind::NotFound, "Double Possibilities did not answer in time.");
    stream.set_write_timeout(Some(patience.connect)).map_err(silent)?;
    stream.set_read_timeout(Some(patience.answer)).map_err(silent)?;
    let payload = body.to_string();
    // HTTP/1.0 with `Connection: close`: the answer is the bytes up to the close, never chunked.
    let request = format!(
        "POST {route} HTTP/1.0\r\nHost: {address}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    );
    stream.write_all(request.as_bytes()).map_err(silent)?;
    let mut raw = Vec::new();
    stream.take(MAX_REPLY + 1).read_to_end(&mut raw).map_err(silent)?;
    if raw.len() as u64 > MAX_REPLY {
        return Err(unreadable());
    }
    split_reply(&raw)
}

/// The status and the body of an HTTP reply; a chunked body is joined, though HTTP/1.0 should never get one.
fn split_reply(raw: &[u8]) -> AppResult<(u16, Vec<u8>)> {
    let end = raw.windows(4).position(|window| window == b"\r\n\r\n").ok_or_else(unreadable)?;
    let head = std::str::from_utf8(raw.get(..end).ok_or_else(unreadable)?).map_err(|_| unreadable())?;
    let mut lines = head.split("\r\n");
    let status: u16 = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse().ok())
        .ok_or_else(unreadable)?;
    let chunked = lines.any(|line| {
        let line = line.to_ascii_lowercase();
        line.starts_with("transfer-encoding:") && line.contains("chunked")
    });
    let body = raw.get(end + 4..).ok_or_else(unreadable)?;
    Ok((status, if chunked { unchunk(body).ok_or_else(unreadable)? } else { body.to_vec() }))
}

/// The data of a chunked body: `<hex size>\r\n<data>\r\n` until the empty chunk.
fn unchunk(mut body: &[u8]) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    loop {
        let line_end = body.windows(2).position(|window| window == b"\r\n")?;
        let size_text = std::str::from_utf8(body.get(..line_end)?).ok()?;
        let size = usize::from_str_radix(size_text.split(';').next()?.trim(), 16).ok()?;
        body = body.get(line_end + 2..)?;
        if size == 0 {
            return Some(data);
        }
        data.extend_from_slice(body.get(..size)?);
        body = body.get(size + 2..)?;
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

    use std::net::TcpListener;
    use std::thread::JoinHandle;

    use rbl_index::testing::{library_from, TestTrack};

    use super::*;

    fn library() -> Library {
        library_from(&[
            TestTrack { id: 10, title: "Seed", artist: "A", bpm_x100: 17_400, key: "5A", ..TestTrack::default() },
            TestTrack { id: 20, title: "First", artist: "B", bpm_x100: 17_400, key: "5A", ..TestTrack::default() },
            TestTrack { id: 30, title: "Second", artist: "C", bpm_x100: 17_500, key: "4A", ..TestTrack::default() },
            TestTrack { id: 40, title: "Third", artist: "D", bpm_x100: 17_300, key: "6A", ..TestTrack::default() },
        ])
    }

    /// Whether the bytes read so far hold a whole request: the head and as many body bytes as it announces.
    fn whole(seen: &[u8]) -> bool {
        let Some(end) = seen.windows(4).position(|window| window == b"\r\n\r\n") else { return false };
        let head = String::from_utf8_lossy(&seen[..end]).to_ascii_lowercase();
        let wanted: usize = head
            .lines()
            .find_map(|line| line.strip_prefix("content-length:").map(|value| value.trim().parse().unwrap()))
            .unwrap_or(0);
        seen.len() >= end + 4 + wanted
    }

    /// A searcher that answers one request with `reply`, and hands back the request it got.
    fn searcher(reply: Vec<u8>) -> (String, JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut seen = Vec::new();
            let mut buffer = [0_u8; 1024];
            while !whole(&seen) {
                let read = stream.read(&mut buffer).unwrap();
                if read == 0 {
                    break;
                }
                seen.extend_from_slice(&buffer[..read]);
            }
            stream.write_all(&reply).unwrap();
            String::from_utf8_lossy(&seen).into_owned()
        });
        (address, handle)
    }

    fn http(status: &str, body: &str) -> Vec<u8> {
        format!("HTTP/1.0 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).into_bytes()
    }

    #[test]
    fn partners_come_back_as_rows_of_this_library_in_the_searchers_order() {
        let body = json!({
            "seed": { "id": "10" },
            "candidates": [
                { "id": "30", "score": 91.5, "fit": 87.2, "key_distance": 1, "bpm_diff_pct": 0.57 },
                { "id": "999", "score": 90.0, "fit": 80.0 },
                { "id": "20", "score": 88.0 },
                { "id": "10", "score": 87.0 },
                { "id": "40", "score": 70.0, "fit": 60.0 },
            ],
            "pro_pending": true,
        })
        .to_string();
        let (address, request) = searcher(http("200 OK", &body));
        let found = find(&library(), &address, "10", 2, Kind::Double, Settings::new(10, true)).unwrap();
        let request = request.join().unwrap();

        assert!(request.starts_with("POST /suggest/partners HTTP/1.0\r\n"), "{request}");
        let sent: Value = serde_json::from_str(request.split("\r\n\r\n").nth(1).unwrap()).unwrap();
        assert_eq!(
            sent,
            json!({ "seed_id": "10", "limit": 4, "with_score": true, "score_top": 2, "score_budget": 35.0 }),
            "asked for more than shown, so a gap does not shorten the list, and only the shown ones get the score column"
        );

        assert_eq!(found.seed, "10");
        let titles: Vec<&str> = found.partners.iter().map(|p| p.row.title.as_str()).collect();
        assert_eq!(titles, ["Second", "First"], "the searcher's order, the unknown track and the seed itself left out, cut to the limit");
        assert_eq!(found.partners[0].fit, Some(87.2));
        assert_eq!(found.partners[0].key_distance, Some(1.0));
        assert_eq!(found.partners[1].fit, None, "a pair with no percentage has none");
        assert_eq!(found.partners[0].row.track_no, 1);
        assert_eq!(found.partners[1].row.track_no, 2);
        assert_eq!(found.missing, 1);
        assert!(found.pro_pending);
        assert_eq!(found.issue, None);
    }

    #[test]
    fn a_reply_shaped_like_the_real_searchers_reads_whole() {
        // Copied from what POST /suggest/partners answered on the real library (2026-12-18): floats where a whole number
        // could stand, a null percentage because the seed has no profile, and a summary object named "fit" at the top.
        let body = json!({
            "seed": { "id": "10", "title": "Seed", "artist": "A", "bpm": 174.0, "camelot": "5A", "energy": 6, "duration_sec": 281.0, "has_file": true },
            "mode": "double",
            "candidates": [
                { "id": "20", "title": "First", "artist": "B", "bpm": 174.0, "camelot": "5A", "energy": 6, "duration_sec": 274.0, "has_file": true,
                  "score": 100.0, "key_distance": 0.0, "transition_type": "SAME", "bpm_diff_pct": 0.0, "energy_diff": 0, "pro": null, "followed": 0, "fit": null },
                { "id": "30", "title": "Second", "artist": "C", "bpm": 175.0, "camelot": "4A", "energy": 6, "duration_sec": 346.0, "has_file": true,
                  "score": 97.5, "key_distance": 1.0, "transition_type": "ADJ", "bpm_diff_pct": 0.57, "energy_diff": 0, "pro": null, "followed": 0, "fit": null },
            ],
            "pool": 16670,
            "passed_stage1": 3758,
            "pro_pending": false,
            "issue": null,
            "fit": { "scored": 0, "unprofiled": 3732, "model": true, "seed_profiled": false },
        })
        .to_string();
        let (address, request) = searcher(http("200 OK", &body));
        let found = find(&library(), &address, "10", 10, Kind::Double, Settings::new(10, true)).unwrap();
        request.join().unwrap();

        assert_eq!(found.partners.len(), 2);
        assert_eq!(found.partners[0].fit, None, "no profile, no percentage");
        assert_eq!(found.partners[0].key_distance, Some(0.0));
        assert_eq!(found.partners[1].key_distance, Some(1.0));
        assert_eq!(found.partners[1].bpm_diff_pct, Some(0.57));
        assert_eq!(found.partners[0].score, 100.0);
        assert_eq!(found.issue, None);
        assert!(!found.pro_pending);
        assert_eq!(found.missing, 0);
    }

    #[test]
    fn what_the_searcher_says_is_there_to_offer_is_passed_on() {
        let body = json!({ "candidates": [], "issue": "the seed has no key or BPM" }).to_string();
        let (address, request) = searcher(http("200 OK", &body));
        let found = find(&library(), &address, "10", 10, Kind::Double, Settings::new(10, true)).unwrap();
        request.join().unwrap();
        assert!(found.partners.is_empty());
        assert_eq!(found.issue.as_deref(), Some("the seed has no key or BPM"));
    }

    #[test]
    fn a_searcher_that_is_not_running_is_said_plainly() {
        // A port that was free a moment ago and has nobody on it now.
        let address = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().to_string();
        let error = find(&library(), &address, "10", 10, Kind::Double, Settings::new(10, true)).unwrap_err();
        assert_eq!(error.kind, ErrorKind::NotFound);
        assert!(error.message.contains("not running") && error.message.contains(&address), "{}", error.message);
    }

    #[test]
    fn a_refusal_carries_the_searchers_own_reason() {
        let body = json!({ "detail": "the seed is not in the loaded library" }).to_string();
        let (address, request) = searcher(http("404 Not Found", &body));
        let error = find(&library(), &address, "10", 10, Kind::Double, Settings::new(10, true)).unwrap_err();
        request.join().unwrap();
        assert_eq!(error.kind, ErrorKind::NotFound);
        assert!(error.message.contains("the seed is not in the loaded library"), "{}", error.message);
    }

    #[test]
    fn a_searcher_without_the_route_is_told_apart_from_a_track_it_does_not_know() {
        let (address, request) = searcher(http("404 Not Found", &json!({ "detail": "Not Found" }).to_string()));
        let error = find(&library(), &address, "10", 10, Kind::Double, Settings::new(10, true)).unwrap_err();
        request.join().unwrap();
        assert!(error.message.contains("cannot look for partners yet"), "{}", error.message);
    }

    #[test]
    fn an_answer_that_is_not_json_is_unreadable_not_a_crash() {
        let (address, request) = searcher(http("200 OK", "<html>not what was asked</html>"));
        let error = find(&library(), &address, "10", 10, Kind::Double, Settings::new(10, true)).unwrap_err();
        request.join().unwrap();
        assert_eq!(error.kind, ErrorKind::Malformed);
    }

    #[test]
    fn a_track_the_library_does_not_hold_is_refused_before_anything_is_asked() {
        // No searcher at this address: had it been asked, the error would say it is not running.
        let error = find(&library(), "127.0.0.1:1", "12345", 10, Kind::Double, Settings::default()).unwrap_err();
        assert_eq!(error.kind, ErrorKind::NotFound);
        assert!(error.message.contains("not in the library"), "{}", error.message);
    }

    #[test]
    fn a_player_is_given_the_library_ids_in_the_searchers_order() {
        let body = json!({ "candidates": [{ "id": "30" }, { "id": "999" }, { "id": "20" }, { "id": "10" }, { "id": "40" }] }).to_string();
        let (address, request) = searcher(http("200 OK", &body));
        let ids = partner_ids_at(&library(), &address, 10, Kind::Double, Settings::new(3, true));
        request.join().unwrap();
        assert_eq!(ids, [30, 20, 40], "the searcher's order, the track the library lacks and the seed itself left out");
    }

    #[test]
    fn a_player_is_given_nothing_when_the_searcher_cannot_say() {
        // Nothing listens there.
        let address = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().to_string();
        assert_eq!(partner_ids_at(&library(), &address, 10, Kind::Double, Settings::new(10, true)), Vec::<u32>::new());
        // A searcher that answers with something else.
        let (address, request) = searcher(http("200 OK", "<html>no</html>"));
        assert_eq!(partner_ids_at(&library(), &address, 10, Kind::Double, Settings::new(10, true)), Vec::<u32>::new());
        request.join().unwrap();
        // A track the library does not hold is not asked about at all.
        assert_eq!(partner_ids_at(&library(), "127.0.0.1:1", 12345, Kind::Double, Settings::new(10, true)), Vec::<u32>::new());
    }

    #[test]
    fn transitions_are_asked_for_in_the_searchers_transition_mode_and_its_database_order() {
        let body = json!({
            "seed": { "id": "10" },
            "mode": "transition",
            "candidates": [
                { "id": "30", "score": 100.0, "key_distance": 0.0, "bpm_diff_pct": 0.0, "transition_type": "SAME" },
                { "id": "999", "score": 100.0 },
                { "id": "20", "score": 93.9, "key_distance": 1.0, "bpm_diff_pct": 0.57 },
                { "id": "10", "score": 90.0 },
            ],
            "pro_pending": false,
        })
        .to_string();
        let (address, request) = searcher(http("200 OK", &body));
        let found = find(&library(), &address, "10", 2, Kind::Transition, Settings::new(10, true)).unwrap();
        let request = request.join().unwrap();

        assert!(request.starts_with("POST /suggest/partners HTTP/1.0\r\n"), "{request}");
        let sent: Value = serde_json::from_str(request.split("\r\n\r\n").nth(1).unwrap()).unwrap();
        assert_eq!(
            sent,
            json!({ "seed_id": "10", "limit": 4, "mode": "transition", "sort": "db" }),
            "the transition mode, in the order of the searcher's own NEXT list, and more than shown, as for a double"
        );

        let titles: Vec<&str> = found.partners.iter().map(|p| p.row.title.as_str()).collect();
        assert_eq!(titles, ["Second", "First"], "the searcher's order, the unknown track and the seed itself left out");
        assert_eq!(found.partners[0].fit, None, "a transition has no ear's percentage");
        assert_eq!(found.partners[0].score, 100.0);
        assert_eq!(found.partners[1].key_distance, Some(1.0));
        assert_eq!(found.partners[1].bpm_diff_pct, Some(0.57));
        assert_eq!(found.missing, 1);
    }

    #[test]
    fn a_searcher_that_answers_a_transition_with_doubles_is_not_believed() {
        // One from before the transition mode: it takes the request and answers in its default mode.
        let body = json!({ "mode": "double", "candidates": [{ "id": "20", "fit": 70.0 }] }).to_string();
        let (address, request) = searcher(http("200 OK", &body));
        let error = find(&library(), &address, "10", 10, Kind::Transition, Settings::new(10, true)).unwrap_err();
        request.join().unwrap();
        assert_eq!(error.kind, ErrorKind::NotFound);
        assert!(error.message.contains("cannot look for transitions yet"), "{}", error.message);

        // One that does not say which mode it answered in is no better.
        let (address, request) = searcher(http("200 OK", &json!({ "candidates": [{ "id": "20" }] }).to_string()));
        let error = find(&library(), &address, "10", 10, Kind::Transition, Settings::new(10, true)).unwrap_err();
        request.join().unwrap();
        assert!(error.message.contains("cannot look for transitions yet"), "{}", error.message);
    }

    #[test]
    fn a_player_is_given_the_transitions_in_the_searchers_order() {
        let body = json!({
            "mode": "transition",
            "candidates": [{ "id": "40" }, { "id": "999" }, { "id": "20" }, { "id": "10" }, { "id": "30" }],
        })
        .to_string();
        let (address, request) = searcher(http("200 OK", &body));
        let ids = partner_ids_at(&library(), &address, 10, Kind::Transition, Settings::new(2, true));
        let request = request.join().unwrap();
        assert!(request.contains("\"mode\":\"transition\""), "{request}");
        assert_eq!(ids, [40, 20], "the searcher's order, cut to what the player shows");

        // A searcher that answered with doubles gives a player nothing, not the wrong list.
        let (address, request) = searcher(http("200 OK", &json!({ "mode": "double", "candidates": [{ "id": "20" }] }).to_string()));
        assert_eq!(partner_ids_at(&library(), &address, 10, Kind::Transition, Settings::new(10, true)), Vec::<u32>::new());
        request.join().unwrap();
    }

    #[test]
    fn the_searcher_is_found_by_whether_anything_listens() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        assert!(listening_at(&address));
        drop(listener);
        assert!(!listening_at(&address));
        assert!(!listening_at("not an address"));
    }

    #[test]
    fn a_chunked_answer_is_joined() {
        let body = json!({ "candidates": [{ "id": "20", "fit": 70.0 }] }).to_string();
        let (first, second) = body.split_at(10);
        let chunked = format!("{:x}\r\n{first}\r\n{:x}\r\n{second}\r\n0\r\n\r\n", first.len(), second.len());
        let reply = format!("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{chunked}").into_bytes();
        let (address, request) = searcher(reply);
        let found = find(&library(), &address, "10", 10, Kind::Double, Settings::new(10, true)).unwrap();
        request.join().unwrap();
        assert_eq!(found.partners.len(), 1);
        assert_eq!(found.partners[0].fit, Some(70.0));
    }

    #[test]
    fn the_settings_start_at_ten_and_the_whole_narrowing_and_are_kept_in_range() {
        assert_eq!(Settings::default(), Settings { length: 10, narrowed: true, pick: Pick::Ear, order: Order::Ear, score: true, two: false });
        assert_eq!(
            Settings::new(25, false),
            Settings { length: 25, narrowed: false, pick: Pick::Ear, order: Order::Ear, score: true, two: false }
        );
        assert_eq!(Settings::new(0, true).length, 1, "none is not a list: the shortest one");
        assert_eq!(Settings::new(500, true).length, MAX_LIMIT, "more than the searcher answers with is what it answers with");
    }

    #[test]
    fn a_request_says_so_only_when_the_searchers_narrowing_is_not_wanted() {
        // The searcher narrows unless told not to, so a request that wants it is the request it always was.
        assert_eq!(Kind::Double.request("10", 4, true), json!({ "seed_id": "10", "limit": 4 }));
        assert_eq!(
            Kind::Transition.request("10", 4, true),
            json!({ "seed_id": "10", "limit": 4, "mode": "transition", "sort": "db" })
        );
        assert_eq!(Kind::Double.request("10", 4, false), json!({ "seed_id": "10", "limit": 4, "use_scope": false }));
        assert_eq!(
            Kind::Transition.request("10", 4, false),
            json!({ "seed_id": "10", "limit": 4, "mode": "transition", "sort": "db", "use_scope": false })
        );
    }

    #[test]
    fn a_list_asked_without_the_narrowing_says_so_to_the_searcher() {
        let body = json!({ "mode": "double", "candidates": [{ "id": "20" }], "scope": null }).to_string();
        let (address, request) = searcher(http("200 OK", &body));
        let found = find(&library(), &address, "10", 3, Kind::Double, Settings::new(10, false)).unwrap();
        let request = request.join().unwrap();
        let sent: Value = serde_json::from_str(request.split("\r\n\r\n").nth(1).unwrap()).unwrap();
        assert_eq!(sent, json!({ "seed_id": "10", "limit": 6, "use_scope": false, "with_score": true, "score_top": 3, "score_budget": 35.0 }));
        assert_eq!(found.narrowing, None);

        // And a player is given the same: its list is made from the part of the library the user chose, or all of it.
        let (address, request) = searcher(http("200 OK", &json!({ "candidates": [{ "id": "30" }] }).to_string()));
        assert_eq!(partner_ids_at(&library(), &address, 10, Kind::Double, Settings::new(3, false)), [30]);
        assert!(request.join().unwrap().contains("\"use_scope\":false"));
    }

    #[test]
    fn the_part_of_the_library_the_searcher_drew_from_is_passed_on() {
        let narrowed = json!({
            "candidates": [{ "id": "20" }],
            "scope": { "paths": 6, "tracks": 3455 },
        })
        .to_string();
        let (address, request) = searcher(http("200 OK", &narrowed));
        let found = find(&library(), &address, "10", 3, Kind::Double, Settings::new(10, true)).unwrap();
        request.join().unwrap();
        assert_eq!(found.narrowing, Some(Narrowing { playlists: 6, tracks: 3455 }));
        assert_eq!(found.partners.len(), 1);

        // Nothing inside it is still a narrowing, and says how big it was.
        let empty = json!({ "candidates": [], "scope": { "paths": 1, "tracks": 0 } }).to_string();
        let (address, request) = searcher(http("200 OK", &empty));
        let found = find(&library(), &address, "10", 3, Kind::Double, Settings::new(10, true)).unwrap();
        request.join().unwrap();
        assert!(found.partners.is_empty());
        assert_eq!(found.narrowing, Some(Narrowing { playlists: 1, tracks: 0 }));

        // A searcher from before the narrowing, or one that drew from everything, says nothing or null.
        for reply in [json!({ "candidates": [] }), json!({ "candidates": [], "scope": null }), json!({ "candidates": [], "scope": "no" })] {
            let (address, request) = searcher(http("200 OK", &reply.to_string()));
            let found = find(&library(), &address, "10", 3, Kind::Double, Settings::new(10, true)).unwrap();
            request.join().unwrap();
            assert_eq!(found.narrowing, None, "{reply}");
        }
    }
    #[test]
    fn what_the_lists_are_picked_and_ordered_by_is_read_from_the_words_preferences_keep() {
        assert_eq!(
            ["ear", "score", "random", "best", ""].map(Pick::parse),
            [Pick::Ear, Pick::Score, Pick::Random, Pick::Ear, Pick::Ear],
            "anything else is the ear's percentage"
        );
        assert_eq!(["ear", "score", "picked", "x"].map(Order::parse), [Order::Ear, Order::Score, Order::Picked, Order::Ear]);
        let chosen = Settings::new(25, true).choosing(Pick::Random, Order::Score, false);
        assert_eq!((chosen.length, chosen.narrowed, chosen.pick, chosen.order, chosen.score), (25, true, Pick::Random, Order::Score, false));
    }

    #[test]
    fn the_second_of_two_lists_is_picked_by_the_other_figure() {
        assert_eq!([Pick::Ear, Pick::Score, Pick::Random].map(Pick::other), [Pick::Score, Pick::Ear, Pick::Ear]);
        assert_eq!([Pick::Ear, Pick::Score, Pick::Random].map(Pick::word), ["ear", "score", "random"]);
        let first = Settings::new(25, false).choosing(Pick::Ear, Order::Score, false).with_two(true);
        let second = first.second();
        assert_eq!(
            (second.pick, second.length, second.narrowed, second.order, second.score, second.two),
            (Pick::Score, 25, false, Order::Score, false, true)
        );
        assert_eq!(second.second().pick, Pick::Ear, "the other of the other is the first");
        assert_eq!(Settings::default().choosing(Pick::Random, Order::Ear, true).second().pick, Pick::Ear, "after a random list, the ear's");
        assert!(!Settings::default().two, "one list of doubles until the user asks for two");
        assert!(!Settings::default().with_two(true).with_two(false).two);
    }

    #[test]
    fn the_second_list_asks_the_searcher_for_the_other_pick() {
        let first = Settings::new(10, true).choosing(Pick::Ear, Order::Ear, false).with_two(true);
        assert_eq!(Kind::Double.ask("10", 8, 4, first, FOR_THE_MENU), json!({ "seed_id": "10", "limit": 8 }));
        assert_eq!(
            Kind::Double.ask("10", 8, 4, first.second(), FOR_THE_MENU),
            json!({ "seed_id": "10", "limit": 8, "pick": "score", "shortlist": 60, "with_score": true, "score_top": 4, "score_budget": 35.0 })
        );
        // A player is given the second list's ids from the same question, asked of the searcher with that pick.
        let (address, request) = searcher(http("200 OK", &json!({ "candidates": [{ "id": "30" }] }).to_string()));
        assert_eq!(partner_ids_at(&library(), &address, 10, Kind::Double, first.second()), [30]);
        assert!(request.join().unwrap().contains("\"pick\":\"score\""));
    }

    #[test]
    fn a_double_asks_for_the_pick_and_the_pair_scores_only_when_they_are_wanted() {
        let plain = Settings::new(10, true).choosing(Pick::Ear, Order::Ear, false);
        assert_eq!(Kind::Double.ask("10", 8, 4, plain, FOR_THE_MENU), json!({ "seed_id": "10", "limit": 8 }), "no pick, no column: the request it always was");
        // The column is on unless the user turned it off, and only the shown ones get a score.
        let column = Settings::new(10, true);
        assert_eq!(
            Kind::Double.ask("10", 8, 4, column, FOR_THE_MENU),
            json!({ "seed_id": "10", "limit": 8, "with_score": true, "score_top": 4, "score_budget": 35.0 })
        );
        assert_eq!(Kind::Double.ask("10", 8, 4, column, FOR_A_PLAYER), json!({ "seed_id": "10", "limit": 8 }), "a player's list has no column to fill");
        // Picking by the score needs the scores wherever the list is for, but a player gives the searcher little time for them.
        let by_score = plain.choosing(Pick::Score, Order::Ear, false);
        assert_eq!(
            Kind::Double.ask("10", 8, 4, by_score, FOR_A_PLAYER),
            json!({ "seed_id": "10", "limit": 8, "pick": "score", "shortlist": 60, "with_score": true, "score_top": 4, "score_budget": 3.0 })
        );
        // Long lists are picked from more: three times the length shown.
        assert_eq!(
            Kind::Double.ask("10", 50, 25, by_score, FOR_THE_MENU)["shortlist"],
            json!(75),
            "three times what is shown, not what is asked for"
        );
        let ordered = plain.choosing(Pick::Random, Order::Score, false);
        assert_eq!(
            Kind::Double.ask("10", 8, 4, ordered, FOR_THE_MENU),
            json!({ "seed_id": "10", "limit": 8, "pick": "random", "with_score": true, "score_top": 4, "score_budget": 35.0 }),
            "a list ordered by the score needs them too"
        );
        let wide = Settings::new(10, false).choosing(Pick::Ear, Order::Ear, false);
        assert_eq!(Kind::Double.ask("10", 8, 4, wide, FOR_THE_MENU), json!({ "seed_id": "10", "limit": 8, "use_scope": false }));
        // A transition is asked as it always was, whatever was chosen: it has no ear's percentage and no pair score.
        assert_eq!(
            Kind::Transition.ask("10", 8, 4, by_score, FOR_THE_MENU),
            json!({ "seed_id": "10", "limit": 8, "mode": "transition", "sort": "db" })
        );
    }

    #[test]
    fn a_list_is_ordered_after_it_is_cut_to_what_the_searcher_picked() {
        let body = json!({ "mode": "double", "candidates": [
            { "id": "20", "fit": 10.0, "pair_score": 90.0 },
            { "id": "30", "fit": 50.0, "pair_score": 10.0 },
            { "id": "40", "fit": 99.0, "pair_score": 99.0 },
        ] })
        .to_string();
        for (order, wanted) in [(Order::Picked, ["First", "Second"]), (Order::Ear, ["Second", "First"]), (Order::Score, ["First", "Second"])] {
            let (address, request) = searcher(http("200 OK", &body));
            let settings = Settings::new(10, true).choosing(Pick::Ear, order, true);
            let found = find(&library(), &address, "10", 2, Kind::Double, settings).unwrap();
            request.join().unwrap();
            let titles: Vec<&str> = found.partners.iter().map(|p| p.row.title.as_str()).collect();
            assert_eq!(titles, wanted, "{order:?}: the track the pick left out, though best by both figures, does not come back in");
        }
    }

    #[test]
    fn the_ones_without_the_figure_come_last_in_the_order_the_searcher_gave() {
        let body = json!({ "candidates": [
            { "id": "20", "pair_score": 10.0 },
            { "id": "30", "fit": 40.0 },
            { "id": "40", "pair_score": 20.0 },
        ] })
        .to_string();
        for (order, wanted) in [(Order::Ear, ["Second", "First", "Third"]), (Order::Score, ["Third", "First", "Second"])] {
            let (address, request) = searcher(http("200 OK", &body));
            let found = find(&library(), &address, "10", 3, Kind::Double, Settings::new(10, true).choosing(Pick::Ear, order, true)).unwrap();
            request.join().unwrap();
            let titles: Vec<&str> = found.partners.iter().map(|p| p.row.title.as_str()).collect();
            assert_eq!(titles, wanted, "{order:?}");
        }
    }

    #[test]
    fn a_transition_list_keeps_the_searchers_order_whatever_the_doubles_are_ordered_by() {
        let body = json!({ "mode": "transition", "candidates": [{ "id": "20", "fit": 1.0 }, { "id": "30", "fit": 90.0 }] }).to_string();
        let (address, request) = searcher(http("200 OK", &body));
        let found = find(&library(), &address, "10", 2, Kind::Transition, Settings::new(10, true).choosing(Pick::Score, Order::Ear, true)).unwrap();
        request.join().unwrap();
        let titles: Vec<&str> = found.partners.iter().map(|p| p.row.title.as_str()).collect();
        assert_eq!(titles, ["First", "Second"]);
    }

    #[test]
    fn the_pair_score_and_what_the_searcher_did_about_it_are_passed_on() {
        let body = json!({
            "candidates": [{ "id": "20", "pair_score": 63.4 }, { "id": "30", "pair_score": null }, { "id": "40" }],
            "scoring": { "model": true, "wanted": 3, "scored": 1, "pending": 2, "unscorable": 0, "pick": "fit" },
        })
        .to_string();
        let (address, request) = searcher(http("200 OK", &body));
        let found = find(&library(), &address, "10", 3, Kind::Double, Settings::new(10, true).choosing(Pick::Ear, Order::Picked, true)).unwrap();
        request.join().unwrap();
        let scores: Vec<Option<f64>> = found.partners.iter().map(|p| p.pair_score).collect();
        assert_eq!(scores, [Some(63.4), None, None], "a null or a missing score is none");
        assert_eq!(found.scoring, Some(Scoring { model: true, scored: 1, pending: 2 }));

        // A searcher from before the pair scores says nothing, or something that is not a summary.
        for reply in [json!({ "candidates": [] }), json!({ "candidates": [], "scoring": null }), json!({ "candidates": [], "scoring": "no" })] {
            let (address, request) = searcher(http("200 OK", &reply.to_string()));
            let found = find(&library(), &address, "10", 3, Kind::Double, Settings::new(10, true)).unwrap();
            request.join().unwrap();
            assert_eq!(found.scoring, None);
        }
        // A summary without a trained model says so.
        let (address, request) = searcher(http("200 OK", &json!({ "candidates": [], "scoring": { "model": false } }).to_string()));
        let found = find(&library(), &address, "10", 3, Kind::Double, Settings::new(10, true)).unwrap();
        request.join().unwrap();
        assert_eq!(found.scoring, Some(Scoring { model: false, scored: 0, pending: 0 }));
    }
}
