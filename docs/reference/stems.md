# Stems for a CDJ-2000NXS2 with the Stems firmware mod

[Documentation](../README.md) · [User guide](../user/usb-export.md#stems-for-a-modded-cdj-2000nxs2) · [USB export pipeline](usb-export-pipeline.md)

This fork only. The modded player mutes drums, bass, vocals and the rest of a
track separately when the USB holds that track's stems in `CDJMODS/`, in
[OverCue's open format](https://github.com/OverCue-gg/overcue-stems-format).
**Generate Stems** and **Remove Stems** in the track list's right-click menu
make them and take them off, for one track or any number of selected ones.

rbxport does not separate audio itself. It runs `stemkeszito`, a program of
its own: the one `RBXPORT_STEM_TOOL` names, otherwise
`~/.local/bin/stemkeszito`. Without it the two menu items say it is not
installed, and nothing else changes.

## When stems are made, and when they reach a USB

| Step | What happens |
| --- | --- |
| Generate Stems | The library's files are separated into a store on this computer. A track already there takes no time. |
| ↳ then, at once | Connected USBs that hold any of the tracks get their stems. |
| Any export to a USB | Stems of the marked tracks on it are written once the export has finished. |
| Remove Stems | The marks go, and connected USBs give those stems up. The store keeps its copy. |

The player finds stems by the track's id in `export.pdb`, and a track has one
only after an export. That is why the stems of a track that is on no USB yet
wait for its export.

A track loaded over LINK from rbxport gets no stems. The mod looks for them on
the deck's own USB or SD card, or on another player's (tested by its author in
an emulator only), and asks a computer for nothing: in the log of a load from
rbxport the player read the audio file and never looked up `CDJMODS`
(2026-12-14). There is nothing to serve until the mod looks for it.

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

## The stem maker's protocol

`stemkeszito gep` reads one JSON line on standard input, and writes JSON lines
on standard output. Anything on standard error goes to rbxport's log.

```json
{"store": ["/music/a.mp3", "/music/b.flac"]}
{"stick": "/media/usb", "make": [12, 40], "remove": [7], "keep_free": 1000000000}
```

`make` and `remove` are track ids of the USB's `export.pdb`. `keep_free` may be
left out: 5 % of the USB, at most 1 GB, stays free for the next export.

```json
{"item": 0, "state": "start"}
{"item": 0, "state": "done"}
{"item": 1, "state": "skipped", "reason": "rate", "detail": "…"}
{"state": "end", "removed": 1}
```

`item` counts from 0 in `store` or `make`. `removed` is how many of `remove`
had stems.

| `state` of an item | Meaning | `reason` |
| --- | --- | --- |
| `ready` | Had its stems already | |
| `done` | Made now | |
| `skipped` | Cannot have stems | `format`, `rate` (not 44.1 kHz), `length` (over 50 minutes) |
| `failed` | Did not work out this time | `missing`, `space`, `store`, `error` |

The last line is `end`, or `{"state": "error", "reason": …, "detail": …}` when
nothing more can be done: `index` (another program's or a damaged
`CDJMODS`, left as it is), `store`, `model` or `error`. Closing standard input
asks it to stop; it ends without a last line. On a USB it first brings the
stems in line with `export.pdb`, whether it is stopped or not.

## Code and tests

| Part | Where |
| --- | --- |
| Running the stem maker, marks, the commands | `src-tauri/src/stems.rs` |
| Stems at the end of an export | `write_export_registered` in `src-tauri/src/commands.rs` |
| The job, and what it says | `src/lib/stems.ts`, `stems` in `src/app/App.tsx` |
| Progress on the USB | state and unit `stems` in `src/lib/exportProgress.ts` |

Separating a long list takes a while, so its job has its own lane in
`src/lib/jobQueue.ts` and library work goes on beside it.

`src-tauri/tests/stems.rs` runs the commands and real exports against a script
standing in for the stem maker. `e2e/stems.spec.ts` drives the menu over
several selected rows. The stem maker itself, its store and its tests belong to
the Double Drop Searcher. No test here covers a real player.
