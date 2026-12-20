# Stems for a CDJ-2000NXS2 with the Stems firmware mod

[Documentation](../README.md) · [User guide](../user/usb-export.md#stems-for-a-modded-cdj-2000nxs2) · [USB export pipeline](usb-export-pipeline.md)

This fork only. The modded player mutes drums, bass, vocals and the rest of a
track separately when the USB it comes from holds its stems in `CDJMODS/`, in
[OverCue's open format](https://github.com/OverCue-gg/overcue-stems-format).
**Generate Stems** and **Remove Stems** in the track list's right-click menu
make them and take them off, for one track or any number of selected ones.
They reach the player on a USB, or over [LINK](#stems-over-link).

rbxport does not separate audio itself. It runs `stemkeszito`, a program of
its own: the one `RBXPORT_STEM_TOOL` names, otherwise
`~/.local/bin/stemkeszito`. Without it the two menu items say it is not
installed, and nothing else changes.

## When stems are made, and when they reach a USB

| Step | What happens |
| --- | --- |
| Generate Stems | The library's files are separated into a store on this computer. A track already there takes no time. |
| ↳ then, at once | Connected USBs that hold any of the tracks get their stems, and so does the stem bank for LINK. |
| Any export to a USB | Stems of the marked tracks on it are written once the export has finished. |
| LINK turned on | The stem bank is brought in line with the marked tracks. |
| A deck has played a track that has none | It is made on its own, for the stem bank only ([below](#stems-that-make-themselves)). |
| Remove Stems | The marks go, and connected USBs and the stem bank give those stems up. The store keeps its copy. |

The player finds stems by the track's id in `export.pdb`, and a track has one
only after an export. That is why the stems of a track that is on no USB yet
wait for its export.

Marks are the tracks that get stems wherever they are exported: one track's
stems take some 200 MB on the USB, so the others are left without. They are
kept in `stems.json` in the [state directory](backups.md), as
`{"<djmdProperty.DBID>": [djmdContent ids]}`, and set as each track is done, so
a run that is stopped keeps what it finished.

An export of a USB that has a `CDJMODS/index.json` runs the stem maker even
with nothing to write. A track that leaves a USB gives its id to a later one
(`assign_ids` in `rbl-export`), and stems left under that id would be played
over the wrong track. The stem maker drops what no longer matches.

Trouble with the stems never fails the export: the library is complete before
they are started, and the report carries what went wrong (`ExportReport.stems`).
Stop during "Writing stems" keeps the export and the stems written so far.

Generate Stems writes nothing into the library, so it works while rekordbox
runs. Writing to a USB reserves it as an export does, which rekordbox prevents;
the stems are then in the store, marked, and go with the next export.

## Stems over LINK

The mod looks for stems only when a track was loaded from a USB or an SD card,
the deck's own or another player's. A track from rekordbox comes from neither,
so it is dropped before any file is looked for. LINK therefore puts a second
device on the network beside `rekordbox`, the **stem player**: a CDJ-2000NXS2
with a USB called `RBXPORT` in it. That USB holds the whole library, and the
stems of the marked tracks.

| Loaded how | From | Stems |
| --- | --- | --- |
| Dropped on a deck in rbxport, deck marked `STEMS` | the stem player's USB if the track has stems, `rekordbox` if not | yes, where there are any |
| Browsed on the deck, the stem player's USB | the stem player's USB | yes, where there are any |
| Browsed on the deck, `rekordbox` | `rekordbox`, then the stem player's USB | yes, once it is sent again (below) |

A deck is marked `STEMS` once its model is one that takes them (the name has
`NXS2` in it) and it has mounted the stem player's USB. Every other load, and
every other model, goes as it did without stems.

### A load that went without its stems is done again

A deck that took a track from `rekordbox`, or from the stem player's USB before
its stems were made, is sent the same track once more off that USB, with the
load command a drop uses, as soon as the bank holds its stems
(`LinkExport::hand_over_stems`, looked at twice a second). A load starts a
track over, so it is sent only while nothing is being done with it:

- either the load was seen happening, and the deck has not played, cued or
  searched the track since and stands on the beat the load left it at;
- or the track is at rest: paused or cued on one beat for five seconds, and
  not on air on the mixer. A track that is playing is never sent;
- once: a deck that takes the load and falls back to what it had is not sent
  it again until it has held another. A deck that shows nothing of the load
  within two seconds did not take it, and is sent it again (four times at
  most); see below.

A deck still busy with the track it has does not take the command. Seen on a
CDJ-2000NXS2 on 2026-12-18: 4 of 28 commands were answered `1a` with
`[n, 0, 0, 0]` where the others said `[n, 1, 0, 0]`. A deck that takes one
shows `Loading` within a tenth of a second and then makes thirty to fifty
requests to the stem player's database; those 4 showed nothing and asked
nothing. The three with the deck's requests logged had been sent 0.6 to 0.8
seconds after its last request for the track's waveform and beat grid. Such a
track was left without stems, and also when the deck loaded it again by hand,
until another track had been loaded on the deck. Now a load that shows nothing
for two seconds is sent again, and a load from `rekordbox` that begins two
seconds or more after the command is the deck's own and starts the offer over
(`Offer` in `crates/rbl-link/src/lib.rs`, `beacon::Held::first_seen`).

The same happens to a load someone asks for by hand, a drop or a Load to
player: on 2026-12-19 the first two loads asked after LINK was started, half a
minute before, were answered `[n, 0, 0, 0]` and did nothing, and the person
asked again; 6 of 36 commands in all were answered so. The deck's answer is
kept (`beacon::LoadReply`), and a load that was declined is sent again, the
same command, 1.5 seconds after the answer, four times at most
(`LinkExport::retry_declined_loads`, called with the hand-over twice a
second). It is not sent again when the deck has shown a load since the
command, ours taken or one of its own at the deck, nor when it does not answer
at all; and while a deck is to be asked again, what it holds is not sent over
the load (`hand_over_stems` leaves it be).

Four days of the debug logs (2026-12-17 to 20, 141 load commands answered)
say what the declines are: 28 were declined (20%), 113 taken. They come in
runs of up to eight within some 25 seconds after a deck has joined the link
again, and one second after a deck has reached `Cued` on another load; a load
asked in such a run was taken 27 to 38 seconds after the join. Four commands
in all went through the four asks without being taken, and each was taken by
the next ask a half minute later. So a deck that is **not playing** goes on
being asked: every three seconds after the fourth ask, for 45 seconds from the
first (`ASK_FOR`, `ASK_AGAIN_LATER` in `crates/rbl-link/src/lib.rs`). A deck
that is playing keeps the four asks, as a load starts a track over and a late
one would cut into what is on air; it is not found in the beacon's list of
players that are playing, which is where the rule is read from.

A load asked for a deck that has **not mounted the library yet** is no longer
an error (the status bar said "The player could not be told to load that track:
player N has not mounted the library yet", 4 times on 2026-12-19, three of
them shown to the person as an error). It waits: the newest such load of a
deck is kept and sent the moment the deck has mounted, for as long as a minute
(`LinkExport::send_waiting_loads`, called by the reporter thread each tick; a
deck that has not mounted by then drops it). A load asked for a player that
is not on the link at all is still an error.

LINK has no command that moves a player's playhead: the load command names a
track and nothing else. What does move it is the player's own `AUTO CUE` on
`MEMORY`, which cues a track it loads at its first memory cue. So a track at
rest that had been moved in is loaded again with a memory cue at the beat the
deck said it was on, and without the track's memory cues before that one, given
to that deck only and only until the load is in (`IndexCatalog::stand_at`). The
deck shows that cue until it loads something else, and the place is to the
beat, which is as fine as a deck says where it is. A deck that three seconds
after the load is not within a beat of the place is not on `MEMORY`: it has
started the track at the beginning once, and from then on it is sent only what
it has not moved in, until it leaves the link.

Seen on a CDJ-2000NXS2 on 2026-12-17, `AUTO CUE LEVEL` on `MEMORY`: two tracks
moved in and left paused, off air, were sent again five seconds after they
stood still, and came back with their stems. The log shows `the player went
back to where its track stood` at debug level when the check above passes, and
the warning when it does not.

A deck does not load again what it already holds from the same place. Seen on a
CDJ-2000NXS2 on 2026-12-16: sent the load of a track it held from the stem
player's USB, it asked the database about the track again and read no file, so
no stems. A deck that took a track off that USB before its stems were made is
therefore sent `rekordbox`'s first, and the stem player's once it has that in;
it loads twice. A track dropped on such a deck again goes the same way.

A deck that is playing goes on playing: it has the stems the next time it loads
the track.

The stem player joins about three seconds after LINK has its own number, and
only when the stem bank holds stems. It takes the highest of the player numbers
4 to 1 that no deck has. A deck that comes on set to the same number keeps it,
and the stem player returns with another ten seconds later. With four decks on
the network there is no number left, and no stems.

Seen on a CDJ-2000NXS2 with the mod (firmware 1.87, 2026-12-14): it mounted the
stem player's USB a second after the stem player joined, and played a track
with its stems from beginning to end. The mod keeps some five seconds of the
vocal, drums and harmonics files ahead of the playing position; with the track
itself that is about 0.3 MB a second.

### The waveform of what is heard

With a stem muted the player shows the waveform of what is left, from a file
beside the stem files, `stems-<what is heard>-waveform.EXT`
(`stems-vocals-drums-waveform.EXT`). The stem maker writes one for each of the
six combinations, on a USB as well as in the stem bank.

Each is an analysis file with the two scrolling waveforms, `PWV5` and `PWV3`.
The mod takes it only if they have exactly as many columns as the track's own,
and shows the whole track's otherwise. So they are drawn to fit the track's
analysis, in time and in height, and a track that is not analysed has none. The
strip with the whole track needs no file of its own: the mod lowers each of its
columns by as much as the scrolling waveform is lower there.

Stems made without them get them at the next run, which for LINK is the next
time it is turned on. That takes some three seconds a track; nothing is
separated again.

### What the computer has to allow

The stem player needs two things rekordbox does not. When one is missing LINK
runs without stems, and the status bar and Preferences › PRO DJ LINK say why.

**An address of its own.** A deck keeps what it has mounted by address. With
the stem player at rekordbox's address a CDJ-2000NXS2 (1.87) found its USB now
and then, and once it had, it loaded nothing from `rekordbox` any more. So
while LINK is on the network adapter has a second address, taken from the top of
the network (`192.168.1.254` and down) after asking whether a device has it.
NetworkManager adds it to the running connection and takes it off when LINK
stops or rbxport quits. One left by an rbxport that was killed is taken over by
the next, and is gone at the next reconnect in any case. It is a single host's
(`/32`), so the computer goes on sending from the address it had. An adapter that already has a second address in
the network is left alone and that one used, which is also the way without
NetworkManager.

**UDP port 111.** A deck asks a player for its files on port 111, where
rekordbox has 50111. Linux keeps ports below 1024 from ordinary programs until
told otherwise, once:

```sh
echo 'net.ipv4.ip_unprivileged_port_start=111' | sudo tee /etc/sysctl.d/90-rbxport-link.conf
sudo sysctl -p /etc/sysctl.d/90-rbxport-link.conf
```

From then on any program on this computer may listen on ports 111 to 1023. To
take it back, delete the file and restart.

### The stem bank

LINK serves the stems of the marked tracks, and of the tracks that
[made their own](#stems-that-make-themselves), from a folder on this computer,
`link-stems` beside the [backups](backups.md). `RBX/` has a link to the audio
file of each of those tracks, `CDJMODS/` what it has on a USB, with the
library's track ids in place of a USB's. It takes as much room as on a USB, some 200 MB a
track, and 10 GB of the disk is left free.

A track whose file cannot be reached, because its disk is not connected, keeps
its stems there. They go when the track is no longer marked, or one of those
that made their own, or has left the library.

The stem player's database names each track `/RBX/<id>.<extension>`, the stem
player's USB export (`/C/`) has the library under those names, and a track's
stems are found in `CDJMODS/index.json` by that id.

`RBXPORT_LINK_STEMS=0` turns all of it off, and `RBXPORT_LINK_STEMS_DIR` names
another folder for the bank.

## Stems that make themselves

A track without stems gets them without being asked:

- when a deck has it in, from `rekordbox` or from the stem player's USB,
  dropped or browsed: its status says so (`Source::track_loaded`);
- when a player of the application loads it (`deck_load`);
- and, should a load have been missed, when a deck tells it has played it.
  A deck does that 60 seconds after play began: it asks to put the track in
  its history, once for a load. Three plays on three decks were seen in the
  log, on 2026-12-14 and 15, each to the second after play began, and a pause
  had the 60 seconds begin again.

If a player that takes stems is on the link (the name has `NXS2` in it), then:

1. A track that has stems, or that someone took them off with Remove Stems, is
   let be. So is one whose file cannot be reached now.
2. The stem maker separates it into the store, as Generate Stems does, with
   nothing but the processor that is left over (`nice -n 19`), one track at a
   time, the one loaded last first. A track the Double Drop Searcher has
   separated is there at once.
3. The stem bank is brought in line, and the status bar says the track has its
   stems. A deck that still holds it and has not played it is sent it again
   with them ([above](#a-load-that-went-without-its-stems-is-done-again)).

A stem takes effect at a load only: the mod looks for a track's stems when it
loads it. A track that is playing when its stems are ready has them the next
time it is loaded.

A run someone asks for, Generate Stems or Remove Stems, comes first: it stops
the one that makes stems on its own, which has its turn again after it. A track
that cannot have stems (not 44.1 kHz, over 50 minutes, a format the stem maker
does not read) is said so once, and is not asked again until the application is
restarted. After any other failure it is asked again at its next load or play.

These stems go to the stem bank, not to a USB: an export brings the stems of
the marked tracks, which take some 200 MB each. The tracks that made their own
are kept in `stems-auto.json` beside `stems.json`, as
`{"<djmdProperty.DBID>": {"made": [djmdContent ids], "declined": [ids]}}`.
`made` is what the bank holds for them, and `declined` the tracks Remove Stems
took the stems off, which do not make themselves again; Generate Stems on a
track marks it and clears both. A library that has none has no file.

`RBXPORT_AUTO_STEMS=0` turns it off. Without the stem maker, or with
`RBXPORT_LINK_STEMS=0`, nothing happens.

### Stems made ahead

A track that is loaded without stems has them about 16 seconds later (median
of 118 turns on 2026-12-17 to 20: 15.9 s from the track being asked for to the
stem bank holding it, 18.0 s to the status bar's "ready"; the longest 31 s),
and a deck that was sent the track a second time, with them, has them at about
16 s as well. That is too late for a set that moves on at the pace of neuro
drum and bass. So when a deck has a track in, the first few tracks of each list
that deck would show for it (the doubles, the second doubles when there are two
lists, the transitions) are put in the same queue, behind every track a deck
has had or played (`stems::ahead`, `Queue::later` in
`src-tauri/src/stems/auto.rs`). The searcher is asked for those lists on a
thread of its own, with the same settings, and the same question, as when a
player opens them; those that have stems, or whose stems someone took off, are
left out. The lists take turns rank by rank, the deck loaded last first, and at
most 24 tracks wait. A track a deck has in is taken out of the queue as one
made ahead and made first; a track made ahead stops waiting for the turn as
soon as a deck is waiting for one, and goes back to the front of its queue.
One that is being made when a deck asks is finished first (a separation cannot
be taken back without losing its minutes).

The same questions to the searcher warm its pair-score cache, so the list the
player then opens is answered from it.

`RBXPORT_STEMS_AHEAD=n` is how many tracks of each list are made, 3 unless set,
at most 10, `0` for none. A track made ahead takes about 270 MB on this
computer (the stem bank holds 190 MB of it, the shared store 77 MB), and the
bank leaves 10 GB of the disk free as before. The status bar says "Making stems
ahead for …" and "Stems ready ahead for …", and a track that cannot have stems
is not reported as a failure when nobody had loaded it.

What cannot be done from here: the mod reads a track's stems when it loads the
track, and its `STEMS` panel is opened by a touch on the player; the LINK
protocol has neither a command for that nor a way to tell the player that stems
have turned up for the track it is playing. A track that is playing when its
stems are ready has them the next time it is loaded, and one at rest is sent
again with them (above).

## The stem maker's protocol

`stemkeszito gep` reads one JSON line on standard input, and writes JSON lines
on standard output. Anything on standard error goes to rbxport's log.

```json
{"store": ["/music/a.mp3", "/music/b.flac"]}
{"stick": "/media/usb", "make": [12, 40], "remove": [7], "keep_free": 1000000000}
{"link": "/home/me/link-stems", "tracks": [{"id": 12, "source": "/music/a.mp3", "title": "A", "duration": 301, "analysis": "/home/me/share/PIONEER/USBANLZ/P001/ANLZ0000.EXT"}]}
```

`make` and `remove` are track ids of the USB's `export.pdb`. `keep_free` may be
left out: 5 % of the USB, at most 1 GB, stays free for the next export. `link`
brings a stem bank in line with `tracks`: the missing stems are written, and
those of any other track go. `analysis` is the track's `.EXT` file, `null` if
it was not analysed; on a USB the stem maker finds it through `export.pdb`.

```json
{"item": 0, "state": "start"}
{"item": 0, "state": "done"}
{"item": 1, "state": "skipped", "reason": "rate", "detail": "…"}
{"state": "end", "removed": 1}
```

`item` counts from 0 in `store`, `make` or `tracks`. `removed` is how many of
`remove` had stems, or how many tracks left the stem bank.

| `state` of an item | Meaning | `reason` |
| --- | --- | --- |
| `ready` | Had its stems already | |
| `done` | Made now, or had no waveforms yet | |
| `skipped` | Cannot have stems | `format`, `rate` (not 44.1 kHz), `length` (over 50 minutes) |
| `failed` | Did not work out this time | `missing`, `space`, `store`, `error` |

The last line is `end`, or `{"state": "error", "reason": …, "detail": …}` when
nothing more can be done: `index` (another program's or a damaged
`CDJMODS`, left as it is), `link` (a file in the stem bank that is not its
own), `store`, `model` or `error`. Closing standard input
asks it to stop; it ends without a last line. On a USB it first brings the
stems in line with `export.pdb`, whether it is stopped or not.

## Code and tests

| Part | Where |
| --- | --- |
| Running the stem maker, marks, the commands | `src-tauri/src/stems.rs` |
| Stems at the end of an export | `write_export_registered` in `src-tauri/src/commands.rs` |
| The job, and what it says | `src/lib/stems.ts`, `stems` in `src/app/App.tsx` |
| Progress on the USB | state and unit `stems` in `src/lib/exportProgress.ts` |
| The stem bank, and the stem player joining | `write_link_bank` and `join_link` in `src-tauri/src/stems.rs` |
| A deck's load and its report of a play | `Source::track_loaded` and `track_played` in `crates/rbl-link/src/catalog.rs`, `StateSource` in `src-tauri/src/link.rs` |
| Sending a load again with its stems | `Held` and `follow_load` in `crates/rbl-link/src/beacon.rs`, `hand_over_stems` in `crates/rbl-link/src/lib.rs`, the reporter in `src-tauri/src/link.rs` |
| Stems that make themselves, `stems-auto.json` | `src-tauri/src/stems/auto.rs`, `Own` in `src-tauri/src/stems.rs` |
| Stems made ahead for a deck's lists (`RBXPORT_STEMS_AHEAD`) | `ahead`, `candidates`, `Queue::later` in `src-tauri/src/stems/auto.rs`, `track_loaded` in `src-tauri/src/link.rs` |
| A load that waits for the deck to mount, and goes on being asked of a deck at rest | `Waiting`, `next_wait`, `send_waiting_loads`, `next_ask`, `ASK_FOR` in `crates/rbl-link/src/lib.rs` |
| What it says in the status bar | `stems:auto`, `onStemsAuto` in `src/ipc/client.ts`, `src/app/App.tsx` |
| The stem player on the network | `StemPlayer` in `crates/rbl-link/src/beacon.rs` |
| Its servers, and which loads go to it | `attach_stems` and `load_track` in `crates/rbl-link/src/lib.rs` |
| Its address | `crates/rbl-link/src/stem_address.rs` |

Separating a long list takes a while, so its job has its own lane in
`src/lib/jobQueue.ts` and library work goes on beside it.

`src-tauri/tests/stems.rs` runs the commands and real exports against a script
standing in for the stem maker. `e2e/stems.spec.ts` drives the menu over
several selected rows. `crates/rbl-link/tests/link.rs` takes a stand-in deck
through a load with stems over LINK, from the stem player's first packet to the
stem files. The stem maker itself, its store and its tests belong to the Double
Drop Searcher. No test here covers a real player; with one on the network,
`cargo run --release -p rbl-link --example serve <adapter> --stems <stem bank>
--log debug` serves the library without the window, and `load <player> <track
id>` on its standard input sends a track.
