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
| Browsed on the deck, `rekordbox` | `rekordbox` | no, as before |

A deck is marked `STEMS` once its model is one that takes them (the name has
`NXS2` in it) and it has mounted the stem player's USB. Every other load, and
every other model, goes as it did without stems.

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

LINK serves the marked tracks' stems from a folder on this computer,
`link-stems` beside the [backups](backups.md). `RBX/` has a link to each marked
track's audio file, `CDJMODS/` what it has on a USB, with the library's track
ids in place of a USB's. It takes as much room as on a USB, some 200 MB a
track, and 10 GB of the disk is left free.

A marked track whose file cannot be reached, because its disk is not connected,
keeps its stems there. They go when the track is no longer marked or has left
the library.

The stem player's database names each track `/RBX/<id>.<extension>`, the stem
player's USB export (`/C/`) has the library under those names, and a track's
stems are found in `CDJMODS/index.json` by that id.

`RBXPORT_LINK_STEMS=0` turns all of it off, and `RBXPORT_LINK_STEMS_DIR` names
another folder for the bank.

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
