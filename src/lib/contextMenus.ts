/**
 * The two context menus, transcribed from rekordbox rather than designed.
 *
 * Every label is a left-hand key of `german.lang`, and the order, the
 * separators and which entries carry a submarker are the capture's. Items the
 * app cannot do yet are still drawn, greyed, exactly as rekordbox greys the
 * ones a given selection cannot do — a menu that is half the length of the
 * real one is a menu people have to relearn later.
 */
import type { FolderOrder, PartnerPick } from "@/ipc/types";
import { otherPick, pickedByWords } from "./partnerPick";

/**
 * What an entry does, or `null` for one that is only drawn.
 *
 * The parameterised ones carry their target after a colon: the playlist a
 * track goes to, the device it is exported to.
 */
export type TrackAction =
  | "analyse"
  | "generateStems"
  | "removeStems"
  | "importToCollection"
  | "analysisLock"
  | "analysisUnlock"
  | `addToPlaylist:${string}`
  | "addToTagList"
  | "reloadTag"
  | `exportTrack:${string}`
  | "resetPlayCount"
  | "convertMemoryCues"
  | "removeFromPlaylist"
  | "removeFromTagList"
  | "removeFromHistory"
  | "removeFromCollection"
  | "showInformation"
  | "showInFinder"
  | "loadPlayer1"
  | "loadPlayer2"
  /** Ours: ask the double-drop searcher for the ten best double partners of the track. */
  | "doublePartners"
  /** Ours: a partner picked from that list, by its track id; the menu then asks which player. */
  | `doublePick:${string}`
  /** Ours: back from the question "which player" to the list of partners. */
  | "doubleBack"
  /** Ours: the player the picked partner goes to, as `deck1`, `deck2` or `link3`. */
  | `doubleLoad:${string}`
  /** Ours: the same four steps for the second of two lists of doubles, picked by the other figure. */
  | "doublePartners2"
  | `doublePick2:${string}`
  | "doubleBack2"
  | `doubleLoad2:${string}`
  /** Ours: ask the searcher for the ten best tracks to play after the track, as its next track in a mix. */
  | "transitionPartners"
  /** Ours: one of those picked, by its track id; the menu then asks which player. */
  | `transitionPick:${string}`
  /** Ours: back from the question "which player" to the list of transitions. */
  | "transitionBack"
  /** Ours: the player the picked track goes to, as `deck1`, `deck2` or `link3`. */
  | `transitionLoad:${string}`
  | "autoRelocate"
  | "relocate"
  /** A device track into one of its own library's playlists. */
  | `deviceAddToPlaylist:${string}`;

export type TreeAction =
  | `exportTo:${string}`
  | "exportM3u8"
  | "exportTxt"
  | "createPlaylist"
  | "createSmartPlaylist"
  | "editSmartPlaylist"
  | "createFolder"
  | "addArtwork"
  | "rename"
  | "delete"
  | "addToShortcut"
  | "tagFromPlayers"
  /** This app's own: a My Tag on every track below the node, or off them. */
  | "tagTracks"
  | "untagTracks"
  /** This app's own: an intelligent playlist of the newest tracks, newest first. */
  | "createNewestPlaylist"
  | "sortItems"
  /**
   * This app's own: Order by on a folder or the Playlists heading. A folder is put in the order and kept in it as lists come
   * and go; `manual` stops keeping it in any.
   */
  | `orderBy:${FolderOrder | "manual"}`;

/** The deck's ≡ menu: the choices it changes, and the one thing it does. */
export type DeckAction =
  | "waveformBlue"
  | "waveformRgb"
  | "waveform3band"
  | "analyse"
  | "exportLoopWav"
  | `exportTrack:${string}`
  | "beatPosition"
  | "beatToMemoryBars"
  | "beatToMemoryBeats"
  | "waveformClickOn"
  | "waveformClickOff";

export interface MenuEntry<A> {
  /** The label, as `german.lang` spells it. */
  label: string;
  /** What it runs. `null` is drawn and greyed: rekordbox has it, we do not. */
  action: A | null;
  /** Opens a submenu, drawn with rekordbox's arrow. */
  submenu?: boolean;
  /**
   * The submenu's own rows, when there is one behind the arrow.
   *
   * Absent with `submenu` set is rekordbox's arrow over nothing: the entry is
   * drawn and greyed, because a menu missing half its rows is a menu people
   * have to relearn later.
   */
  items?: readonly MenuRow<A>[];
  /** A rule beyond "we have it": no playlist to remove from, and so on. */
  needs?: "playlist" | "history" | "file" | "loose" | "track";
  /**
   * Live over files the library does not hold as well: the files are
   * imported first, then the entry runs on the tracks they became.
   */
  importsLoose?: boolean;
  /** In a submenu of choices, the one in force: drawn with a tick. */
  checked?: boolean;
  /** Drawn with a spinner: the row stands for work that is still going on. */
  busy?: boolean;
  /** Small text at the row's right edge: a percentage, a key. */
  detail?: string;
  /**
   * More small figures, left of `detail`, one column each: the pair score of a partner in the double-drop list. A list gives every
   * row as many as the others, so the columns line up.
   */
  figures?: readonly string[];
  /** Its hover text, for what a label cut short does not show. */
  tip?: string;
  /** Choosing it leaves the menu open, because the next step is in the same submenu. */
  keepOpen?: boolean;
}

/** A separator between groups. */
export const SEPARATOR = "-" as const;

export type MenuRow<A> = MenuEntry<A> | typeof SEPARATOR;

/**
 * Right-clicking a track, top to bottom as the capture has it.
 *
 * The greyed entries are not oversights. `Get Info from iTunes` reads
 * iTunes's own record of a track, which this does not keep; `Track Type`
 * and `Add New Analysis Data` are greyed in rekordbox 7.2.11 itself over
 * a track of the collection [OBS 2026-09-18]; `Auto Load Hot Cue` writes a
 * column whose "off" spelling has never been seen [UNKNOWN]; `Track
 * information` is the KUVO switch, left alone. `Load`, `Add To Playlist`
 * and `Export Track` are filled in by `trackMenuFor` below, which knows
 * the players, the playlists and the sticks there are.
 *
 * The cloud entries are gone rather than greyed: there is no cloud library
 * behind this app to sync with, so drawing the row promises a feature that is
 * not coming. `Analyze Track` writes the result to the library — the grid,
 * the waveforms, the BPM and the key — so it is a write, greyed while
 * rekordbox holds the file. `Import To Collection` is live over a file the
 * Explorer lists and greyed over a track, which is already in.
 *
 * What is live follows the rows' state, not the view [OBS rekordbox 7,
 * Winrig 2026-10-08, issue #105]. In the Explorer, a file the collection
 * holds gets a track's menu: Import To Collection greyed, Analyze Track,
 * Analysis Lock and Remove from Collection live. A file it does not hold
 * gets the reverse of those four, and Add To Playlist stays live, importing
 * the file on the way in. rekordbox also leaves Add To Tag List, Reload Tag,
 * Export Track, Reset DJ Play Count and Show information live over such a
 * file; what each does to it there has not been observed [UNKNOWN], so
 * they stay greyed here until it has.
 *
 * `Generate Stems` and `Remove Stems` are this application's own: stems for
 * a CDJ-2000NXS2 with the Stems firmware mod (docs/reference/stems.md).
 * They leave the library as it is, so they stay live while rekordbox runs.
 */
export const TRACK_MENU: readonly MenuRow<TrackAction>[] = [
  { label: "Load", action: null, submenu: true },
  SEPARATOR,
  { label: "Import To Collection", action: "importToCollection", needs: "loose" },
  { label: "Analyze Track", action: "analyse" },
  { label: "Generate Stems", action: "generateStems", needs: "track" },
  { label: "Remove Stems", action: "removeStems", needs: "track" },
  // Ours too: asks the double-drop searcher; what is under its arrow is filled in by `trackMenuFor`. It has an action of its
  // own, run by the click, which starts the calculation while the menu stays open.
  { label: "Calculate 10 Best Double Possibilities", action: "doublePartners", submenu: true, needs: "track" },
  // The same question for what follows the track instead of what plays with it.
  { label: "Calculate 10 Best Transition Possibilities", action: "transitionPartners", submenu: true, needs: "track" },
  {
    label: "Analysis Lock",
    action: null,
    submenu: true,
    // rekordbox's two rows, On and Off [OBS 7.2.11, 2026-09-18]. The lock
    // is the GRID panel's, this application's own until a recording says
    // where rekordbox keeps it.
    items: [
      { label: "On", action: "analysisLock", needs: "track" },
      { label: "Off", action: "analysisUnlock", needs: "track" },
    ],
  },
  SEPARATOR,
  { label: "Add To Playlist", action: null, submenu: true },
  { label: "Add To Tag List", action: "addToTagList", needs: "track" },
  { label: "Reload Tag", action: "reloadTag", needs: "track" },
  { label: "Get Info from iTunes", action: null },
  { label: "Track Type", action: null, submenu: true },
  SEPARATOR,
  { label: "Export Track", action: null, submenu: true },
  SEPARATOR,
  // Its two rows [OBS 7.2.11, 2026-09-18], greyed: the "off" spelling of
  // `HotCueAutoLoad` has never been seen.
  {
    label: "Auto Load Hot Cue",
    action: null,
    submenu: true,
    items: [
      { label: "Enable Auto Load Hot Cue", action: null },
      { label: "Disable Auto Load Hot Cue", action: null },
    ],
  },
  { label: "Reset DJ Play Count", action: "resetPlayCount" },
  { label: "Add New Analysis Data", action: null },
  { label: "Convert Memory Cues to Hot Cues", action: "convertMemoryCues" },
  SEPARATOR,
  { label: "Remove from Playlist", action: "removeFromPlaylist", needs: "playlist" },
  { label: "Remove from Collection", action: "removeFromCollection" },
  { label: "Remove from History", action: "removeFromHistory", needs: "history" },
  SEPARATOR,
  { label: "Show information", action: "showInformation" },
  { label: "Show in Finder", action: "showInFinder", needs: "file" },
  SEPARATOR,
  // Publish / Do not publish, the KUVO delivery switch [OBS 7.2.11,
  // 2026-09-18]: drawn, and left alone by Chris's word.
  {
    label: "Track information",
    action: null,
    submenu: true,
    items: [
      { label: "Publish", action: null },
      { label: "Do not publish", action: null },
    ],
  },
];

/** The heading over `MISSING_TRACK_MENU`. */
export const MISSING_TRACK_TITLE = "File is Missing";

/**
 * Right-clicking a track whose file is missing: rekordbox's own short menu
 * in place of `TRACK_MENU`, under the heading "File is Missing" [OBS
 * rekordbox 7.2.14, Winrig chris-win11 2026-10-08, issue #201, and the
 * reporter's rekordbox on macOS]. A cloud-shared track whose file is on
 * another computer is not this: rekordbox marks it `?` and keeps the full
 * menu, with Load greyed [OBS same session].
 */
export const MISSING_TRACK_MENU: readonly MenuRow<TrackAction>[] = [
  { label: "Auto Relocate", action: "autoRelocate" },
  { label: "Relocate", action: "relocate" },
  { label: "Remove from Collection", action: "removeFromCollection" },
];

/**
 * Right-clicking the tree, top to bottom as the capture has it
 * (docs/screenshots context-menu-tree@2x, over a playlist).
 *
 * `Delete` and `Export` take the node's own word — rekordbox writes "Delete
 * Folder" over a folder and "Delete Playlist" over a playlist, so this does
 * too; the folder's menu is its own list [OBS 7.2.11, 2026-09-18].
 *
 * `Playlist display setting` stays greyed, as rekordbox 7.2.11 greys it
 * over a playlist and a folder of the collection [OBS 2026-09-18].
 *
 * `Create New Intelligent Playlist` sits between Create New Playlist and
 * Create New Folder on every one of these menus: the Playlists heading, a
 * folder, a playlist and an intelligent playlist. An intelligent playlist's
 * menu opens with `Edit the Intelligent Playlist` and a separator, ahead of
 * Export Playlist [OBS static, rekordbox 7.2.19 arm64
 * `BrowsePopupMenuManager::showTreeViewPopupMenu` @0x100118eec: the three
 * create rows at @0x100119530..0x1001195c8 (folder and root, attribute 1)
 * and @0x10011b07c..0x10011b118 (playlists), the edit row at @0x10011af90
 * when the attribute is 4; the labels are the Strings at 0x1056cb2d0 and
 * 0x1056cb500, set from those literals @0x101b96768 and its neighbours].
 * `Add To Shortcut` stays `Add To Shortcut` on a playlist that is one
 * already [OBS 7.2.11, 2026-09-18: rekordbox even takes it twice]; a
 * shortcut goes away from its own menu, `shortcutMenu` below.
 *
 * The cloud rows rekordbox draws first — "Cloud Library Sync", "Auto Upload"
 * and "Batch Auto Upload setting" — and "Collaborative playlist" are left
 * out rather than greyed. There is no cloud library behind this app, so the
 * rows would promise a feature that is not coming, which is a different
 * thing from one not built yet.
 *
 * `tagging` is a row that is this app's own, as Generate Stems is on a
 * track's menu: whether a playlist is the one a player's TAG TRACK button also
 * puts its track in (experimental). Left out, the menu is rekordbox's alone;
 * an intelligent playlist takes no track by hand, so it never has the row.
 *
 * `own` adds the rest of this app's rows at the foot: My Tag on every track
 * below a folder or in a playlist (Add My Tag to All Tracks, and taking it off
 * again), and Create Newest Tracks Playlist, which is on the Playlists heading
 * as well. Left out, the menu is rekordbox's alone.
 *
 * `order` is the same kind of row, on a folder and on the Playlists heading: Order by, with the four orders (by name, by the
 * day a list was made, either way round) and Manual. It says which one is in force, `null` for none; left out, the row is
 * not drawn. It is there on an empty folder too, because it is also the order the next list made in it goes by.
 */
export function treeMenu(
  kind: "playlist" | "smartPlaylist" | "folder" | "collection",
  devices: readonly MenuTarget[] = [],
  hasChildren = true,
  tagging?: boolean,
  own = false,
  order?: FolderOrder | null,
): readonly MenuRow<TreeAction>[] {
  const newest: MenuEntry<TreeAction> = { label: "Create Newest Tracks Playlist", action: "createNewestPlaylist" };
  const ownRows: MenuRow<TreeAction>[] = own
    ? [
        SEPARATOR,
        { label: "Add My Tag to All Tracks", action: "tagTracks" },
        { label: "Remove My Tag from All Tracks", action: "untagTracks" },
        newest,
      ]
    : [];
  // Sort Items, on a folder and on the Playlists heading, only while there
  // is something under it: rekordbox leaves the row out of an empty one's
  // menu rather than greying it [OBS static, rekordbox 7.2.19 arm64
  // `showTreeViewPopupMenu`: the item, id -0x67, is added @0x10011b404 only
  // when `BrowseTreeViewItem::hasSubItem` @0x10011b3d0 is true, between
  // Delete Folder (Delete All on the heading) and Add To Shortcut, on both
  // menus].
  // Order by is the fork's own, and goes under Sort Items: the same thing once, and then for good.
  const orderRows: MenuRow<TreeAction>[] = order === undefined ? [] : [orderByRow(order)];
  const sortedRows: MenuRow<TreeAction>[] = [...(hasChildren ? [{ label: "Sort Items", action: "sortItems" as const }] : []), ...orderRows];
  const sortRows: MenuRow<TreeAction>[] = sortedRows.length > 0 ? [...sortedRows, SEPARATOR] : [];
  // `Export Playlist` and `Export Folder` list the connected drives and write
  // to the one chosen; there is no folder picker behind them [OBS rekordbox 7
  // on Windows, Winrig 2026-10-08, issue #142: the submenu held one row,
  // "D:ssd", for the one drive besides C:]. With nothing connected the arrow
  // is greyed over nothing, as Export Track's is [ASSUME: the capture had a
  // drive connected].
  const exportRow = (label: string): MenuEntry<TreeAction> => devices.length > 0
    ? { label, action: null, submenu: true, items: devices.map((d) => ({ label: d.name, action: `exportTo:${d.id}` as const })) }
    : { label, action: null, submenu: true };
  if (kind === "collection") {
    return [
      { label: "Create New Playlist", action: "createPlaylist" },
      { label: "Create New Intelligent Playlist", action: "createSmartPlaylist" },
      { label: "Create New Folder", action: "createFolder" },
      ...(sortedRows.length > 0 ? [SEPARATOR, ...sortedRows] : []),
      ...(own ? [SEPARATOR, newest] : []),
    ];
  }
  const folder = kind === "folder";
  const smart = kind === "smartPlaylist";
  if (folder) {
    // rekordbox's folder menu [OBS 7.2.11, 2026-09-18]: no artwork, no
    // file export, and Sort Items, which puts the folder's children in
    // name order. Rename is not in it either (a double click on the row);
    // it is kept here beside Delete as on a playlist [ASSUME].
    return [
      exportRow("Export Folder"),
      SEPARATOR,
      { label: "Create New Playlist", action: "createPlaylist" },
      { label: "Create New Intelligent Playlist", action: "createSmartPlaylist" },
      { label: "Create New Folder", action: "createFolder" },
      SEPARATOR,
      { label: "Playlist display setting", action: null },
      SEPARATOR,
      { label: "Rename Folder", action: "rename" },
      { label: "Delete Folder", action: "delete" },
      SEPARATOR,
      ...sortRows,
      { label: "Add To Shortcut", action: "addToShortcut" },
      ...ownRows,
    ];
  }
  // An intelligent playlist is exported, renamed and deleted like any other;
  // what it cannot do is take tracks by hand, which its rows never offer.
  return [
    ...(smart ? [{ label: "Edit the Intelligent Playlist", action: "editSmartPlaylist" as const }, SEPARATOR] : []),
    exportRow("Export Playlist"),
    SEPARATOR,
    { label: "Create New Playlist", action: "createPlaylist" },
    { label: "Create New Intelligent Playlist", action: "createSmartPlaylist" },
    { label: "Create New Folder", action: "createFolder" },
    SEPARATOR,
    { label: "Playlist display setting", action: null },
    SEPARATOR,
    { label: "Add Artwork", action: "addArtwork" },
    SEPARATOR,
    // Rename is not in the capture [ASSUME]: rekordbox renames from a double
    // click on the row. It sits with Delete because the two are the same kind
    // of thing — the node itself rather than what is in it.
    { label: "Rename Playlist", action: "rename" },
    { label: "Delete Playlist", action: "delete" },
    SEPARATOR,
    {
      label: "Export a playlist to a file",
      action: null,
      submenu: true,
      items: [
        { label: "m3u8", action: "exportM3u8" },
        { label: "txt", action: "exportTxt" },
      ],
    },
    SEPARATOR,
    { label: "Add To Shortcut", action: "addToShortcut" },
    ...(tagging === undefined || smart ? [] : [
      SEPARATOR,
      { label: tagging ? "Stop Adding Tracks Tagged on Players" : "Add Tracks Tagged on Players", action: "tagFromPlayers" as const },
    ]),
    ...ownRows,
  ];
}

/** The orders a folder can be kept in, in the words the status line uses ("Ordered Fresh by name (A to Z)"); the menu capitalises them. */
export const ORDER_WORDS: Readonly<Record<FolderOrder, string>> = {
  name: "name (A to Z)",
  "-name": "name (Z to A)",
  created: "date created (oldest first)",
  "-created": "date created (newest first)",
};

/** The order of the Order by submenu's rows. */
const ORDER_CHOICES: readonly FolderOrder[] = ["name", "-name", "created", "-created"];

/** Order by: the orders, with the one in force ticked, and Manual (no order kept) ticked when there is none. */
function orderByRow(current: FolderOrder | null): MenuEntry<TreeAction> {
  return {
    label: "Order by",
    action: null,
    submenu: true,
    items: [
      ...ORDER_CHOICES.map(
        (order): MenuEntry<TreeAction> => ({
          label: ORDER_WORDS[order].replace(/^./, (first) => first.toUpperCase()),
          action: `orderBy:${order}`,
          checked: current === order,
        }),
      ),
      SEPARATOR,
      { label: "Manual (keep no order)", action: "orderBy:manual", checked: current === null },
    ],
  };
}

/** What the Devices tree's menus do over a stick's own playlists. */
export type DeviceTreeAction = "deviceCreatePlaylist" | "deviceCreateFolder" | "deviceDelete" | "deviceImportPlaylist";

/**
 * Right-clicking under a stick in the Devices tree: its Playlists heading, a
 * folder, or a playlist of one of its libraries, top to bottom as rekordbox
 * 7.2.14 draws them [OBS Winrig 2026-10-08, `parity/issue-186/rekordbox-02`,
 * `-07` and `-18`; the folder's from `BrowsePopupMenuManager::
 * showTreeViewPopupMenu` @0x1000efa7c, static, rekordbox 7.2.11 macOS].
 *
 * Live are the edits this app makes to a stick: Create New Playlist and
 * Create New Folder, and Delete. There is no Rename row: rekordbox renames
 * a stick's playlist or folder only by clicking it once selected
 * (`FolderListTreeViewItem::isEditableItem` @0x1016c7868), and so does the
 * tree here. Import Playlist copies a stick's playlist into the collection
 * (`FolderListTreeViewItem::clickEventWithRigthButton` @0x1016c7ab4, item
 * -107, sends it to `DatabaseIF::importDevicePlaylist`). Import Folder,
 * Delete All, Sort Items, artwork, export to a file and shortcuts are drawn
 * greyed.
 */
export function deviceTreeMenu(kind: "devicePlaylists" | "deviceFolder" | "devicePlaylist"): readonly MenuRow<DeviceTreeAction>[] {
  const create: MenuRow<DeviceTreeAction>[] = [
    { label: "Create New Playlist", action: "deviceCreatePlaylist" },
    { label: "Create New Folder", action: "deviceCreateFolder" },
  ];
  if (kind === "devicePlaylists") {
    return [
      ...create,
      SEPARATOR,
      { label: "Import Folder", action: null },
      SEPARATOR,
      { label: "Delete All", action: null },
      SEPARATOR,
      { label: "Sort Items", action: null },
      SEPARATOR,
      { label: "Add To Shortcut", action: null },
    ];
  }
  if (kind === "deviceFolder") {
    return [
      ...create,
      SEPARATOR,
      { label: "Import Folder", action: null },
      SEPARATOR,
      { label: "Delete Folder", action: "deviceDelete" },
      SEPARATOR,
      { label: "Sort Items", action: null },
      SEPARATOR,
      { label: "Add To Shortcut", action: null },
    ];
  }
  return [
    { label: "Add Artwork", action: null },
    SEPARATOR,
    { label: "Import Playlist", action: "deviceImportPlaylist" },
    SEPARATOR,
    { label: "Delete Playlist", action: "deviceDelete" },
    SEPARATOR,
    { label: "Export a playlist to a file", action: null, submenu: true },
    SEPARATOR,
    { label: "Add To Shortcut", action: null },
  ];
}

/**
 * Right-clicking tracks of a stick's own library, as rekordbox 7.2.14 draws
 * it [OBS Winrig 2026-10-08, `parity/issue-186/rekordbox-09` under All
 * Tracks and `-12` in a playlist]: Add To Playlist lists that library's
 * playlists, and inside a playlist Remove from Playlist takes the tracks
 * out. Delete Track, which takes the file off the stick, the waveform and
 * collection rows and Show information are drawn greyed.
 *
 * rekordbox's submenu nests the library's folders; this one lists the
 * playlists flat, as the collection's Add To Playlist here does.
 */
export function deviceTrackMenu(playlists: readonly MenuTarget[], inPlaylist: boolean): readonly MenuRow<TrackAction>[] {
  const add: MenuEntry<TrackAction> = playlists.length > 0
    ? { label: "Add To Playlist", action: null, submenu: true, items: playlists.map((p) => ({ label: p.name, action: `deviceAddToPlaylist:${p.id}` as const })) }
    : { label: "Add To Playlist", action: null, submenu: true };
  return [
    add,
    inPlaylist
      ? { label: "Remove from Playlist", action: "removeFromPlaylist", needs: "playlist" }
      : { label: "Delete Track", action: null },
    { label: "Retrieve the waveform from collection", action: null },
    { label: "Update Collection", action: null },
    SEPARATOR,
    { label: "Show information", action: null },
  ];
}

export type ShortcutAction = "deleteShortcut";

/**
 * A shortcut's own menu, over its button: one row, "Delete Shortcut"
 * [OBS 7.2.11, 2026-09-18, docs/screenshots/shortcuts-column-7.2.11@2x].
 * That is the only way a shortcut goes; the playlist's tree menu does not
 * offer it.
 */
export function shortcutMenu(): readonly MenuRow<ShortcutAction>[] {
  return [{ label: "Delete Shortcut", action: "deleteShortcut" }];
}

/** What is in a menu, for the caller to decide what an entry can do. */
export interface MenuContext {
  /** The view is a playlist, so a track can be taken out of it. */
  inPlaylist: boolean;
  /** The view is a history session, so a play can be taken off it. */
  inHistory?: boolean;
  /** The track's file is known, so the OS can be asked to show it. */
  hasFile: boolean;
  /**
   * The rows are files the Explorer lists, not tracks of the library: they
   * can be imported, and nothing that needs a track can take them.
   */
  loose?: boolean;
  /** The library is open read-only, because rekordbox is running. */
  readOnly: boolean;
}

/** What the deck's menu shows, so it can tick what is in force. */
export interface DeckMenuState {
  waveformColor: "blue" | "rgb" | "3band";
  beatCount: "position" | "toMemoryBars" | "toMemoryBeats";
  waveformClick: boolean;
  /** The deck has a loop set, so there is one to export. */
  hasLoop?: boolean;
  /** The connected sticks Export Track offers. */
  devices?: readonly MenuTarget[];
}

/**
 * The ≡ at the foot of the deck, top to bottom as rekordbox draws it
 * (capture of 7.2.11's player menu). The waveform colour, the beat count and
 * the waveform click are Preferences › View's own choices, reachable from
 * here as well; each submenu ticks what is in force. Export Track lists the
 * connected sticks; Export Loop As WAV is live while the deck has a loop,
 * greyed otherwise as rekordbox greys it with nothing to export. Active
 * Loop Playback stays greyed: it writes `djmdCue.ActiveLoop`, whose "on"
 * value has never been seen [UNKNOWN: 0 on every cue in the reference
 * library]. Analyze Track analyses the loaded track and writes the result,
 * as it does from the track list.
 */
export function deckMenu(state: DeckMenuState): readonly MenuRow<DeckAction>[] {
  const tick = (on: boolean) => ({ checked: on });
  return [
    {
      label: "Change waveform color",
      action: null,
      items: [
        { label: "BLUE", action: "waveformBlue", ...tick(state.waveformColor === "blue") },
        { label: "RGB", action: "waveformRgb", ...tick(state.waveformColor === "rgb") },
        { label: "3Band", action: "waveform3band", ...tick(state.waveformColor === "3band") },
      ],
    },
    { label: "Analyze Track", action: "analyse" },
    SEPARATOR,
    {
      label: "Beat Count Display",
      action: null,
      items: [
        { label: "Current Position (Bars)", action: "beatPosition", ...tick(state.beatCount === "position") },
        {
          label: "Count to the next MEMORY CUE (Bars)",
          action: "beatToMemoryBars",
          ...tick(state.beatCount === "toMemoryBars"),
        },
        {
          label: "Count to the next MEMORY CUE (Beats)",
          action: "beatToMemoryBeats",
          ...tick(state.beatCount === "toMemoryBeats"),
        },
      ],
    },
    SEPARATOR,
    {
      label: "Export Track",
      action: null,
      submenu: true,
      ...(state.devices && state.devices.length > 0
        ? { items: state.devices.map((d) => ({ label: d.name, action: `exportTrack:${d.id}` as const })) }
        : {}),
    },
    SEPARATOR,
    { label: "Export Loop As WAV", action: state.hasLoop ? "exportLoopWav" : null },
    SEPARATOR,
    { label: "Active Loop Playback", action: null, submenu: true },
    SEPARATOR,
    {
      label: "Click on the waveform for PLAY and CUE",
      action: null,
      // The submenu's wording is [ASSUME]: the capture shows the arrow and
      // not what is behind it. Preferences calls the switch "Disable".
      items: [
        { label: "Enable", action: "waveformClickOn", ...tick(state.waveformClick) },
        { label: "Disable", action: "waveformClickOff", ...tick(!state.waveformClick) },
      ],
    },
  ];
}

/** Writes to the shared library, so rekordbox running is a refusal. */
const WRITES: ReadonlySet<string> = new Set([
  "analyse",
  "importToCollection",
  "createSmartPlaylist",
  "editSmartPlaylist",
  "addArtwork",
  "sortItems",
  "resetPlayCount",
  "convertMemoryCues",
  "removeFromPlaylist",
  "removeFromTagList",
  "addToTagList",
  "reloadTag",
  "removeFromHistory",
  "removeFromCollection",
  "autoRelocate",
  "relocate",
  "createPlaylist",
  "createFolder",
  "rename",
  "delete",
  // A stick's own library: rekordbox holds a mounted stick's database open,
  // so these are refused alongside the library's own writes.
  "deviceCreatePlaylist",
  "deviceCreateFolder",
  "deviceDelete",
  // Writes the collection, not the stick.
  "deviceImportPlaylist",
]);

/** Whether an entry can be clicked. Everything else is drawn and greyed. */
export function enabled<A extends string>(
  entry: MenuEntry<A>,
  context: MenuContext,
): boolean {
  // An entry that opens a submenu does nothing itself; what makes it live is
  // having something under it that is. Ours that have an action of their own
  // (Calculate 10 Best Double Possibilities and Transition Possibilities) are
  // live by that, since what is under them is not there until they have been
  // clicked.
  if (entry.items && entry.action === null) return entriesOf(entry.items).some((row) => enabled(row, context));
  if (entry.action === null) return false;
  if (context.readOnly && (WRITES.has(entry.action) || entry.action.startsWith("addToPlaylist:") || entry.action.startsWith("deviceAddToPlaylist:") || entry.action.startsWith("orderBy:"))) return false;
  if (context.loose === true && entry.needs !== "loose" && entry.needs !== "file" && entry.importsLoose !== true) {
    return entry.action.startsWith("loadPlayer");
  }
  if (entry.needs === "playlist") return context.inPlaylist;
  if (entry.needs === "history") return context.inHistory === true;
  if (entry.needs === "file") return context.hasFile;
  if (entry.needs === "loose") return context.loose === true;
  return true;
}

/** A playlist the Add To Playlist submenu offers, and a stick Export Track and Export Playlist offer. */
export interface MenuTarget {
  id: string;
  name: string;
}

/**
 * The track menu for a layout drawing `players` decks, with the playlists
 * a track can be added to and the sticks it can be exported to.
 *
 * rekordbox lists players 1 to 4 under `Load` whether or not they are on
 * screen; this lists the ones there are, because a player that is not drawn
 * has nowhere to put a track. With none — the Full Browser layout — `Load` is
 * the greyed arrow it is in `TRACK_MENU`. `Add To Playlist` lists the
 * playlists, each under the folders above it as "Folder › Playlist", since
 * a submenu here goes one level deep; intelligent playlists take no track
 * by hand and are left out. `Export Track` lists the connected sticks. A
 * submenu with nothing to list is the greyed arrow.
 *
 * The labels are `german.lang`'s own keys: "Load track to player 1".
 */
export function trackMenuFor(
  players: number,
  playlists: readonly MenuTarget[] = [],
  devices: readonly MenuTarget[] = [],
  // Over the Tag List, "Remove from Playlist" is "Remove from Tag List"
  // [ASSUME: the capture is over a playlist].
  // In the Explorer, rekordbox draws no Convert Memory Cues to Hot Cues row,
  // over an imported file or a loose one [OBS 7, Winrig 2026-10-08].
  // `partnerCount` is how many partners the two Calculate entries ask for (Preferences › Advanced › Double Possibilities):
  // it is in their labels. `double2`, given only when the user wants two lists of doubles, is the second one's submenu: the
  // menu then has a second Calculate entry for it, and both say what they are picked by (`partnerPick` is the first's).
  options: {
    tagList?: boolean;
    explorer?: boolean;
    double?: DoubleMenu;
    double2?: DoubleMenu;
    transition?: DoubleMenu;
    partnerCount?: number;
    partnerPick?: PartnerPick;
  } = {},
): readonly MenuRow<TrackAction>[] {
  const every: MenuRow<TrackAction>[] = [
    { label: "Load track to player 1", action: "loadPlayer1" },
    { label: "Load track to player 2", action: "loadPlayer2" },
  ];
  const decks = every.slice(0, Math.max(0, players));
  const lists: MenuRow<TrackAction>[] = playlists.map((p) => ({
    label: p.name,
    action: `addToPlaylist:${p.id}` as const,
    importsLoose: true,
  }));
  const sticks: MenuRow<TrackAction>[] = devices.map((d) => ({
    label: d.name,
    action: `exportTrack:${d.id}` as const,
    needs: "track" as const,
  }));
  const rows = options.explorer === true
    ? TRACK_MENU.filter((row) => row === SEPARATOR || row.action !== "convertMemoryCues")
    : TRACK_MENU;
  return rows.flatMap((row): MenuRow<TrackAction>[] => {
    if (row === SEPARATOR) return [row];
    if (row.label === "Load" && decks.length > 0) return [{ ...row, items: decks }];
    if (row.action === "doublePartners") {
      // Two lists: each entry says what its list is picked by, and the second has its own steps (`double2`).
      const pick = options.partnerPick ?? "ear";
      const two = options.double2 !== undefined;
      const first: MenuRow<TrackAction> = {
        ...row,
        label: partnerLabel("double", options.partnerCount, two ? pickedByWords(pick) : undefined),
        items: doubleRows(options.double ?? { status: "idle" }),
      };
      if (options.double2 === undefined) return [first];
      return [
        first,
        {
          ...row,
          label: partnerLabel("double2", options.partnerCount, pickedByWords(otherPick(pick))),
          action: "doublePartners2",
          items: doubleRows(options.double2, "double2"),
        },
      ];
    }
    if (row.action === "transitionPartners") {
      return [
        {
          ...row,
          label: partnerLabel("transition", options.partnerCount),
          items: doubleRows(options.transition ?? { status: "idle" }, "transition"),
        },
      ];
    }
    if (row.label === "Add To Playlist" && lists.length > 0) return [{ ...row, items: lists }];
    if (row.label === "Export Track" && sticks.length > 0) return [{ ...row, items: sticks }];
    if (row.label === "Remove from Playlist" && options.tagList === true) {
      return [{ label: "Remove from Tag List", action: "removeFromTagList", needs: "track" }];
    }
    return [row];
  });
}

/** A partner of the double-drop list, as the menu draws it. */
export interface DoubleMenuPartner {
  /** The track's id, which is what picking it names. */
  id: string;
  title: string;
  artist: string;
  /** The ear's percentage, when the searcher has one. */
  fit: number | null;
  /** The pair score of the searcher's double bar, when it worked one out. */
  pairScore?: number | null;
  /** Key and tempo as a short line (`5A · 174`), empty when the track has neither. */
  facts: string;
  /** What the hover text says about the pair: key, tempo, scores. */
  tip: string;
}

/** A place the picked partner can be loaded: a deck of this window, or a CDJ on the link. */
export interface DoubleMenuTarget {
  /** `deck1`, `deck2` or `link3`: what `doubleLoad:` and `transitionLoad:` carry. */
  token: string;
  label: string;
  tip?: string;
}

/** The figures a list of doubles shows next to each track, and what the header over them says. */
export interface DoubleColumns {
  /** What the list was picked by, said short at the header's left: `Best by ear %`, `Best by score`, `Random pick`. */
  picked: string;
  /** Whether the pair score has a column of its own, left of the ear's percentage. */
  score: boolean;
  /** The figure the list is ordered by, marked in the header; `null` where it is as the searcher picked it. */
  sortedBy: "ear" | "score" | null;
}

/** What the Calculate 10 Best Double Possibilities entry, and the Transition Possibilities one, shows under its arrow. */
export type DoubleMenu =
  /** Not asked for yet: the click does that. */
  | { status: "idle" }
  | { status: "loading" }
  | { status: "failed"; message: string }
  /**
   * The partners, best first; `note` says what else there is to know (nothing found, tracks the library lacks), and `narrowing`
   * that the searcher kept to the playlists its review is narrowed to.
   */
  | { status: "list"; partners: readonly DoubleMenuPartner[]; note?: string; narrowing?: string; columns?: DoubleColumns }
  /** One of them is picked: which player does it go to? */
  | { status: "where"; partner: DoubleMenuPartner; targets: readonly DoubleMenuTarget[] };

/**
 * The label of a Calculate entry: how many partners it asks for, ten unless Preferences say otherwise. With two lists of doubles
 * each entry says, in brackets, what its list is picked by (`by`).
 */
export function partnerLabel(kind: PartnerKind, count = 10, by?: string): string {
  return `Calculate ${count} Best ${kind === "transition" ? "Transition" : "Double"} Possibilities${by === undefined ? "" : ` (${by})`}`;
}

/** A partner's name as the list shows it. */
export function doublePartnerName(partner: Pick<DoubleMenuPartner, "title" | "artist">): string {
  return partner.artist === "" ? partner.title : `${partner.artist} \u2013 ${partner.title}`;
}

/**
 * Which of the questions to the searcher a submenu is for: what plays with the track, the same picked the other way (the second of
 * two lists of doubles, `double2`), or what plays after it.
 */
export type PartnerKind = "double" | "double2" | "transition";

/** The action that asks the searcher, for the entry of `kind`; also the one a failed ask offers again. */
function askAction(kind: PartnerKind): TrackAction {
  return kind === "transition" ? "transitionPartners" : kind === "double2" ? "doublePartners2" : "doublePartners";
}

/** The action of picking the partner `id` from the list of `kind`. */
function pickAction(kind: PartnerKind, id: string): TrackAction {
  return kind === "transition" ? `transitionPick:${id}` : kind === "double2" ? `doublePick2:${id}` : `doublePick:${id}`;
}

/** The action of loading the picked partner into the player `token` names. */
function loadAction(kind: PartnerKind, token: string): TrackAction {
  return kind === "transition" ? `transitionLoad:${token}` : kind === "double2" ? `doubleLoad2:${token}` : `doubleLoad:${token}`;
}

/** The action of going back from the question "which player" to the list of `kind`. */
function backAction(kind: PartnerKind): TrackAction {
  return kind === "transition" ? "transitionBack" : kind === "double2" ? "doubleBack2" : "doubleBack";
}

/**
 * The submenu under Calculate 10 Best Double Possibilities (or, for `kind`
 * "transition", Calculate 10 Best Transition Possibilities), for what the
 * calculation has come to: a hint, a spinner, the reason it failed, the ten
 * partners with their percentage, or the players to load the picked one into.
 */
export function doubleRows(menu: DoubleMenu, kind: PartnerKind = "double"): readonly MenuRow<TrackAction>[] {
  switch (menu.status) {
    case "idle":
      return [{ label: "Click to calculate (takes a moment)", action: null }];
    case "loading":
      return [{ label: "Calculating\u2026", action: null, busy: true }];
    case "failed":
      return [
        { label: menu.message, action: null },
        SEPARATOR,
        { label: "Try again", action: askAction(kind), keepOpen: true },
      ];
    case "list": {
      // Few tracks have a percentage so far, and a column of dashes says nothing:
      // where none of the ten has one, the row shows what the order rests on.
      // A transition never has one, so its rows always show key and tempo.
      const anyFit = menu.partners.some((partner) => partner.fit !== null);
      const { columns } = menu;
      // A column of scores beside it already says what the order rests on, and the rows' widths must not differ: the facts are
      // for the list that has nothing else to show.
      const dashes = anyFit || columns?.score === true;
      const rows: MenuRow<TrackAction>[] = menu.partners.map((partner) => ({
        label: doublePartnerName(partner),
        action: pickAction(kind, partner.id),
        ...(columns?.score === true
          ? { figures: [partner.pairScore == null ? "\u2013" : `${Math.round(partner.pairScore)}%`] }
          : {}),
        detail: partner.fit !== null ? `${Math.round(partner.fit)}%` : dashes || partner.facts === "" ? "\u2013" : partner.facts,
        tip: partner.tip,
        keepOpen: true,
      }));
      // The header says what the figures are, which one the list is ordered by, and what it was picked by.
      if (columns !== undefined && rows.length > 0) {
        const marked = (name: "ear" | "score", text: string) => (columns.sortedBy === name ? `${text} \u25be` : text);
        rows.unshift({
          label: columns.picked,
          action: null,
          ...(columns.score ? { figures: [marked("score", "Score")] } : {}),
          detail: dashes ? marked("ear", "Ear") : "Key \u00b7 BPM",
        });
      }
      // Nothing found says so first, and then why: the searcher's reason, or the narrowing that left nothing to offer.
      if (rows.length === 0) rows.push({ label: kind === "transition" ? "No transition found" : "No partner found", action: null });
      const extra = [menu.narrowing, menu.note].filter((text): text is string => text !== undefined && text !== "");
      if (extra.length > 0) rows.push(SEPARATOR, ...extra.map((text): MenuEntry<TrackAction> => ({ label: text, action: null, tip: text })));
      return rows;
    }
    case "where":
      return [
        { label: `Load \u201c${doublePartnerName(menu.partner)}\u201d to:`, action: null },
        SEPARATOR,
        ...(menu.targets.length > 0
          ? menu.targets.map((target): MenuEntry<TrackAction> => ({
              label: target.label,
              action: loadAction(kind, target.token),
              ...(target.tip === undefined ? {} : { tip: target.tip }),
            }))
          : [{ label: "No player to load into (open a deck, or turn LINK on)", action: null } satisfies MenuEntry<TrackAction>]),
        SEPARATOR,
        { label: "Back to the list", action: backAction(kind), keepOpen: true },
      ];
    default:
      return [];
  }
}

/** The removals the Delete key can stand for. */
export type DeleteKeyAction =
  | "removeFromCollection"
  | "removeFromPlaylist"
  | "removeFromHistory"
  | "removeFromTagList";

/**
 * What the Delete key (or ⌫, Backspace) does to the selected tracks of a
 * list showing `source`: the same removal as the menu entry for that list,
 * over the whole selection, or `null` where it does nothing.
 *
 * rekordbox's track list sends both keys to `ListViewer::deleteKeyPressed`
 * [OBS static, rekordbox 7.2.19 arm64: `CustomListBox::keyPressed`
 * @0x100e7c6ac compares the key with `KeyPress::deleteKey` and
 * `KeyPress::backspaceKey`]. That removes the selected rows from the Tag
 * List, from a playlist or a history, and in the Collection asks first and
 * passes every selected track to `DatabaseIF::removeFromCollection`
 * (@0x1004069b8) [OBS static]. The manual says the same of the Collection
 * (p.20, "Press the [Delete] key... Click [OK]") and of a playlist (p.39)
 * [OBS rekordbox 7.2.18 manual]. Elsewhere — the Explorer, Related Tracks,
 * a folder — this app has nothing to remove [ASSUME].
 */
export function deleteKeyAction(source: string): DeleteKeyAction | null {
  switch (source) {
    case "collection":
      return "removeFromCollection";
    case "playlist":
      return "removeFromPlaylist";
    case "history":
      return "removeFromHistory";
    case "tagList":
      return "removeFromTagList";
    default:
      return null;
  }
}

/** The entries of a menu, without its separators. */
export function entriesOf<A>(rows: readonly MenuRow<A>[]): MenuEntry<A>[] {
  return rows.filter((row): row is MenuEntry<A> => row !== SEPARATOR);
}
