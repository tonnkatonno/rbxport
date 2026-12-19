# Documentation

New developers should follow the [developer reading path](../README.md#developer-reading-path).
Commands in these guides run from the repository root unless stated otherwise.

## Development

| Guide | Use it when |
| --- | --- |
| [Getting started](development/getting-started.md) | Setting up a checkout and choosing a safe run mode. |
| [Architecture](development/architecture.md) | Finding the owner of a feature or tracing a request. |
| [Analysis stages](development/analysis-stages.md) | Registering analysis extensions and controlling execution order. |
| [Conventions](development/conventions.md) | Writing code that fits the project. |
| [Product decisions](development/product-decisions.md) | Checking whether a feature fits RBXport's focused scope. |
| [Testing](development/testing.md) | Choosing checks and interpreting their results. |
| [Contributing](../CONTRIBUTING.md) | Reporting an issue or preparing a change for review. |
| [Debugging](development/debugging.md) | Diagnosing failures and managing local output. |
| [Releases](development/releases.md) | Understanding versions, CI, and release operations. |
| [Sentry](development/sentry.md) | Configuring crash reporting for a build. |

## Using the app

- [Track analysis settings](user/analysis-settings.md): choosing stages and queuing a batch.
- [USB export](user/usb-export.md): compatibility conversion and playlist cleanup.
- [Backups](user/backups.md): backup contents, storage, and restoration.
- [Waveform scrubbing](user/waveform-scrubbing.md): drag behavior and its audio filter.
- [Tag into a playlist from a player](user/link-tag-playlist.md): experimental, the TAG TRACK/REMOVE button of a linked player also fills a playlist.
- [My Tag on a folder, the tag filter and newest tracks](user/newest-tracks-and-my-tags.md): tag every track of a folder, filter by tags with AND / OR / NOT, and a newest-first intelligent playlist.
- [The extras folder](user/extras-folder.md): the folder at the top of the tree where the lists made for you are kept.
- [A folder as one list on a player](user/link-folder-as-list.md): the first row of a folder's menu on a linked player lists everything below the folder.
- [Calculate 10 Best Double Possibilities and Transition Possibilities](user/double-possibilities.md): right-click a track for the tracks that fit it as a double drop, or the ones that fit best after it (ten, or as many as you set, from the searcher's narrowing or the whole library), then pick the player to load one into; the players list both for the track they hold.
- [Order by](user/order-by.md): right-click a folder (or the Playlists heading) to keep its lists in an order, by name or by the day they were made, so a list made later goes where the order puts it, newest on top for instance.
- [AppleScript](user/applescript.md): macOS automation, objects, commands, and examples.
- [Nix](user/nix.md): installing, running, developing, and removing the flake.
- [FAQ](user/faq.md): what RBXport is for, and why DJ controllers are not registered or mapped.

## Technical references

- [Library location](reference/library-location.md): which rekordbox library opens, switching it in Database management, and missing drives.
- [USB export format](reference/usb-export-db.md): files, binary records, implementation, verification, and unknowns.
- [USB export pipeline](reference/usb-export-pipeline.md): how an export and selective sync run from the Sync Manager to the stick, their safety checks and recovery, what has been validated, and where to change it.
- [Stems for a modded CDJ-2000NXS2](reference/stems.md): Generate Stems and Remove Stems, when stems reach a USB, how they go over LINK, and the protocol of the program that makes them.
- [Library backups](reference/backups.md): how backups are created and restored, and why.
- [Keyboard commands](reference/shortcut-commands.md): how a key, a menu item and a button run one shared command, and the audit of every bound action against rekordbox's menu bar.
- [Auto Relocate search folders](reference/auto-relocate-search-folders.md): rekordbox's Auto Relocate search-folder preferences compared with rbxport, and the gaps (research for #487).
- [Library Undo coverage](reference/library-undo.md): which library actions Edit › Undo reverses, which are permanent or external, and the follow-up tickets.
- [LINK behavior and hardware coverage](reference/link-testing.md): device dialects, behavior catalog, and physical checks.
- [Analysis crate](../crates/rbl-analysis/README.md): algorithm reading path and evaluation tools.
- [Waveform calibration](reference/waveform-analysis.md): measured overview behavior and its limits.
- [Playback crate](../crates/rbl-deck/README.md): thread model, code map, and test workflow.
- [Playback test fixtures](../crates/rbl-deck/tests/fixtures/README.md): generated audio and regeneration.
- [Licensing](../LICENSING.md): bundled library terms.

## Internal material

The sibling `rbxport-private` checkout contains firmware harnesses, private test
assets, captures, and investigations. Run registered suites through
`npm run tests:private` in this checkout. The private repository's README
explains its layout; its `verification/` directory holds local run evidence.
Keep credentials, installed library backups, and copyrighted test audio out
of the public repository.

## Brand assets

`assets/brand/` contains the app icons, graphics, wordmarks, combined logos,
and reference board. See its `README.txt` for format details. The centered
README logo uses the existing color/white lockup.
