/**
 * Advanced: Database, Browse and Others. Captures docs/screenshots 9.49.32
 * to 9.49.51 PM.
 *
 * Database holds the library's own facts and rekordbox's Database management
 * (the one place rekordbox chooses which library it works on). Browse holds
 * My Tag, Library Protection, Edit Library and the Playback time setting.
 * Others holds BEAT/BPM SYNC, the quantize beat value and play history.
 *
 * Database also holds Auto Relocate Search Folders (a fork addition: the
 * stored preferences and the search already existed, only the controls were
 * missing, so the folders could not be chosen).
 *
 * Not here: Duplicates (hidden), iTunes and rekordbox xml (neither is read), Auto Export and
 * Database management's Move Database (neither is built), colour names, display
 * speed, the long-press menu and the Tag List (none exist here), the
 * export name (link export is not built), hot cue GATE, loop export,
 * Recordings, and every streaming service.
 */
import { useEffect, useRef, useState } from "react";

import { getBackend } from "@/ipc/client";
import type { DatabaseDrive, LibrarySummary } from "@/ipc/types";
import { useTranslation } from "@/i18n";
import { errorMessage } from "@/lib/errorMessage";
import { PARTNER_LIST, PLAYBACK_TIME, QUANTIZE_BEATS } from "@/lib/preferences";
import { usePreferencesContext } from "@/store/usePreferences";
import styles from "./Preferences.module.css";
import { Button, Checkbox, Note, Radios, Section, Select, Slider, Sub, Toggle } from "./controls";

export type AdvancedTab = "database" | "browse" | "others";

export const ADVANCED_TABS: readonly { id: AdvancedTab; label: string }[] = [
  { id: "database", label: "Database" },
  { id: "browse", label: "Browse" },
  { id: "others", label: "Others" },
];

export function AdvancedPane({ tab, summary }: {
  tab: AdvancedTab;
  summary: LibrarySummary | null;
}) {
  const t = useTranslation();
  const { preferences, update } = usePreferencesContext();
  const advanced = preferences.advanced;
  const set = (patch: Partial<typeof advanced>) => update("advanced", patch);
  const dj = preferences.djSystem;
  const [checkingBackup, setCheckingBackup] = useState(false);
  const [writingMyTags, setWritingMyTags] = useState(false);
  const [myTagFailure, setMyTagFailure] = useState<string | null>(null);
  const [unlockWarning, setUnlockWarning] = useState(false);
  const [relocateFailure, setRelocateFailure] = useState<string | null>(null);
  const warningDialog = useRef<HTMLElement>(null);

  useEffect(() => {
    if (unlockWarning) warningDialog.current?.focus();
  }, [unlockWarning]);

  /**
   * Adds a folder Auto Relocate searches. Choosing one also ticks Specified
   * user folders, so it takes effect at once; a folder already listed is not
   * added twice, and cancelling the picker changes nothing.
   */
  const addRelocateFolder = async () => {
    setRelocateFailure(null);
    try {
      const backend = await getBackend();
      const picked = await backend.pickFolder("Add a folder for Auto Relocate to search");
      if (!picked) return;
      if (advanced.relocateFolders.includes(picked)) {
        set({ relocateUserFolders: true });
        return;
      }
      set({ relocateFolders: [...advanced.relocateFolders, picked], relocateUserFolders: true });
    } catch (error) {
      setRelocateFailure(errorMessage(error));
    }
  };

  /**
   * Fork: picks the folder Auto Relocate copies found files into. Cancelling
   * the picker changes nothing, so ticking the box without a folder stays off.
   */
  const chooseCopyFolder = async (tick: boolean) => {
    setRelocateFailure(null);
    try {
      const backend = await getBackend();
      const picked = await backend.pickFolder("Choose the folder Auto Relocate copies found files into");
      if (!picked) return;
      set({ relocateCopyTo: picked, ...(tick ? { relocateCopy: true } : {}) });
    } catch (error) {
      setRelocateFailure(errorMessage(error));
    }
  };

  const setLibraryProtection = async (protectLibrary: boolean) => {
    if (protectLibrary) {
      set({ protectLibrary: true });
      return;
    }
    setCheckingBackup(true);
    try {
      const backend = await getBackend();
      const backups = await backend.listBackups().catch(() => null);
      if (backups && backups.length > 0) {
        set({ protectLibrary: false });
        return;
      }
      setUnlockWarning(true);
    } finally {
      setCheckingBackup(false);
    }
  };

  /**
   * rekordbox's `DetailMyTag::buttonClicked` (7.2.x arm64, static, #605):
   * "This operation can take few minutes." with OK and Cancel; Cancel
   * leaves the switch as it was, OK writes the tags into every tagged
   * track's comment, or takes them off, under "Please wait for a while".
   * rekordbox stores the setting before it writes; here it is stored once
   * the write succeeds, since a protected library refuses it.
   */
  const setMyTagComments = async (on: boolean) => {
    const backend = await getBackend();
    const sure = await backend.confirm(t("This operation can take few minutes."), { yes: t("OK"), no: t("Cancel") });
    if (!sure) return;
    setWritingMyTags(true);
    setMyTagFailure(null);
    try {
      await backend.edits.writeMyTagComments(on);
      set({ myTagComments: on });
    } catch (error) {
      setMyTagFailure(errorMessage(error));
    } finally {
      setWritingMyTags(false);
    }
  };

  if (tab === "browse") {
    return (
      <>
        {/* First on rekordbox's Browse tab (`setPageName`: My Tag, Color,
            ..., Library Protection, Edit Library, Playback time). */}
        <Section title="My Tag">
          <Toggle
            label={'Add "My Tag" to the "Comments"'}
            checked={advanced.myTagComments}
            disabled={writingMyTags}
            onChange={(on) => { void setMyTagComments(on); }}
          />
          {writingMyTags ? <Note>{t("Please wait for a while")}</Note> : null}
          {myTagFailure ? <Note failed>{myTagFailure}</Note> : null}
        </Section>
        <Section title="Library Protection">
          <Toggle
            label="Protect library edit."
            checked={advanced.protectLibrary}
            disabled={checkingBackup}
            onChange={(protectLibrary) => { void setLibraryProtection(protectLibrary); }}
          />
        </Section>
        <Section title="Edit Library">
          <Toggle
            label="Double-click to edit"
            checked={advanced.doubleClickToEdit}
            onChange={(doubleClickToEdit) => set({ doubleClickToEdit })}
          />
        </Section>
        {/* rekordbox 7.2.19's DetailPlaybackTime: a 1–60 slider with the
            value in seconds beside it, under these two lines. PERFORMANCE
            mode there; here, the deck's plays (#540). */}
        <Section title="Playback time setting">
          <Note>{t("The length of time before a track is added to Histories")}</Note>
          <Note>{t("(Length of time before played tracks are displayed in color)")}</Note>
          <Slider
            label="Playback time setting"
            value={advanced.playbackTime}
            range={{ min: PLAYBACK_TIME.min, max: PLAYBACK_TIME.max, step: 1 }}
            ends={[String(PLAYBACK_TIME.min), String(PLAYBACK_TIME.max)]}
            onChange={(playbackTime) => set({ playbackTime })}
          />
          <Sub>{`${advanced.playbackTime} ${t("seconds")}`}</Sub>
        </Section>
        {/* This fork's own: the lists the double-drop searcher fills (Calculate Best Double and Transition Possibilities in the track
            menu, and the lists on a CDJ). */}
        <Section title="Double Possibilities">
          <Note>How many tracks the track menu's Calculate Best Double and Transition Possibilities lists hold, and the lists on a CDJ</Note>
          <Slider
            label="Double Possibilities list length"
            value={dj.partnerListLength}
            range={{ min: PARTNER_LIST.min, max: PARTNER_LIST.max, step: 1 }}
            ends={[String(PARTNER_LIST.min), String(PARTNER_LIST.max)]}
            onChange={(partnerListLength) => update("djSystem", { partnerListLength })}
          />
          <Sub>{`${dj.partnerListLength} ${dj.partnerListLength === 1 ? "track" : "tracks"}`}</Sub>
          <Toggle
            label="Only from the searcher's narrowing"
            checked={dj.partnersNarrowed}
            onChange={(partnersNarrowed) => update("djSystem", { partnersNarrowed })}
          />
          <Note>On, the lists come only from the playlists and folders the searcher's review is narrowed to (Szűkítés), when it has a narrowing. Off, from the whole library.</Note>
          <Sub>Pick the best by</Sub>
          <Select
            label="Pick the best by"
            value={dj.partnerPick}
            choices={[
              { value: "ear", label: "Ear's percentage" },
              { value: "score", label: "Score" },
              { value: "random", label: "Random" },
            ]}
            onChange={(partnerPick) => update("djSystem", { partnerPick })}
          />
          <Note>
            Which tracks make the list of doubles. Ear's percentage: the searcher's own order (the taste level of its review counts). Score:
            the pair score of its double bar, worked out for the closest tracks by the ear's percentage; a pair it has not scored before takes
            about half a second, so the first list is slow and the next ones are quick. Random: any of the tracks that fit in key, tempo and
            energy.
          </Note>
          <Sub>Order the list by</Sub>
          <Select
            label="Order the list by"
            value={dj.partnerOrder}
            choices={[
              { value: "ear", label: "Ear's percentage" },
              { value: "score", label: "Score" },
              { value: "picked", label: "As picked" },
            ]}
            onChange={(partnerOrder) => update("djSystem", { partnerOrder })}
          />
          <Note>How the picked tracks are listed, in the menu and on a CDJ. As picked is the order the searcher chose them in.</Note>
          <Toggle
            label="Show the Score column"
            checked={dj.partnerScoreColumn}
            onChange={(partnerScoreColumn) => update("djSystem", { partnerScoreColumn })}
          />
          <Note>The menu's list of doubles gets the pair score next to the ear's percentage. A list picked or ordered by the score shows it either way.</Note>
          <Toggle
            label="Two lists of doubles"
            checked={dj.partnerTwoLists}
            onChange={(partnerTwoLists) => update("djSystem", { partnerTwoLists })}
          />
          <Note>
            The track menu gets a second Double Possibilities entry, and a CDJ's extras folder a second list of doubles, picked by the other of the
            ear's percentage and the score (after a random pick, by the ear's). The first is picked by what is chosen above. The second works its
            scores out the first time it is opened for a track, which takes a little longer.
          </Note>
        </Section>
        <Section title="Playlists">
          <Sub>When a track is already in the playlist</Sub>
          <Select
            label="When a track is already in the playlist"
            value={advanced.duplicateTracks}
            choices={[
              { value: "ask", label: "Ask every time" },
              { value: "skip", label: "Skip the duplicates" },
              { value: "add", label: "Add the duplicates" },
            ]}
            onChange={(duplicateTracks) => set({ duplicateTracks })}
          />
          <Sub>{t("When importing a playlist from a device")}</Sub>
          <Note>{t("Tracks the collection does not have are copied to PioneerDJ/Imported from Device in your Music folder. Files already there are never replaced.")}</Note>
          <Select
            label={t("When importing a playlist from a device")}
            value={advanced.deviceImportMissing}
            choices={[
              { value: "copy", label: t("Copy missing tracks") },
              { value: "ask", label: t("Ask each import") },
              { value: "matched", label: t("Import only already-matched tracks") },
              { value: "cancel", label: t("Cancel when any track is missing") },
            ]}
            onChange={(deviceImportMissing) => set({ deviceImportMissing })}
          />
          <Sub>{t("When a dropped folder has the same name as a list")}</Sub>
          <Select
            label={t("When a dropped folder has the same name as a list")}
            value={advanced.folderDropClash}
            choices={[
              { value: "copy", label: t("Import as a copy") },
              { value: "replace", label: t("Replace existing") },
              { value: "keep", label: t("Keep existing") },
              { value: "ask", label: t("Ask me") },
            ]}
            onChange={(folderDropClash) => set({ folderDropClash })}
          />
          <Note>{t("Replace existing deletes the list with that name, and every list inside it if it is a folder, without asking. Edit > Undo puts it back.")}</Note>
        </Section>
        {unlockWarning ? <div className={styles.warningBackdrop} role="presentation">
          <section
            ref={warningDialog}
            className={styles.warningDialog}
            role="dialog"
            aria-modal="true"
            aria-label={t("Library Protection")}
            tabIndex={-1}
            onKeyDown={(event) => {
              if (event.key === "Escape") {
                event.stopPropagation();
                setUnlockWarning(false);
              }
            }}
          >
            <h3>{t("Library Protection")}</h3>
            <p>{t("It looks like you haven’t made a backup yet. We strongly recommend creating one before using RBXport.")}</p>
            <div className={styles.warningActions}>
              <Button onClick={() => {
                setUnlockWarning(false);
                set({ protectLibrary: false });
              }}>{t("Unlock anyway")}</Button>
              <Button onClick={() => setUnlockWarning(false)}>{t("Cancel")}</Button>
            </div>
          </section>
        </div> : null}
      </>
    );
  }

  if (tab === "others") {
    return (
      <>
        <Section title="History">
          <Toggle
            label="Record play history"
            checked={advanced.recordHistory}
            onChange={(recordHistory) => set({ recordHistory })}
          />
        </Section>
        <Section title="QUANTIZE BEAT VALUE">
          <Select
            label="Quantize beat value"
            value={advanced.quantizeBeat}
            choices={QUANTIZE_BEATS.map((value) => ({ value, label: value }))}
            onChange={(quantizeBeat) => set({ quantizeBeat })}
          />
        </Section>
        <Section title="BEAT/BPM SYNC">
          <Sub>Sync Type</Sub>
          <Radios
            label="Sync Type"
            nested
            value={advanced.syncType}
            choices={[
              { value: "beat", label: "BEAT SYNC" },
              { value: "bpm", label: "BPM SYNC" },
            ]}
            onChange={(syncType) => set({ syncType })}
          />
          <Toggle
            label="Allow BEAT/BPM SYNC with double/half BPM."
            nested
            checked={advanced.syncDoubleHalf}
            onChange={(syncDoubleHalf) => set({ syncDoubleHalf })}
          />
        </Section>
      </>
    );
  }

  return (
    <>
      <Section title="Library">
        <dl className={styles.facts}>
          <dt>Tracks</dt>
          <dd>{summary ? summary.trackCount.toLocaleString() : "—"}</dd>
          <dt>Playlists</dt>
          <dd>{summary ? summary.playlistCount.toLocaleString() : "—"}</dd>
          <dt>Database version</dt>
          <dd>{summary?.dbVersion ?? "—"}</dd>
          <dt>Editing</dt>
          <dd>
            {summary?.readOnly
              ? "Read-only — rekordbox is running"
              : advanced.protectLibrary
                ? "Protected — see Browse"
                : "Available"}
          </dd>
        </dl>
      </Section>
      <Section title="Auto Relocate Search Folders">
        <Checkbox
          label="Specified user folders"
          checked={advanced.relocateUserFolders}
          onChange={(on) => set({ relocateUserFolders: on })}
        />
        {advanced.relocateFolders.map((folder) => (
          <div key={folder} className={styles.folderRow} data-dim={!advanced.relocateUserFolders || undefined}>
            <span title={folder}>{folder}</span>
            <Button onClick={() => set({ relocateFolders: advanced.relocateFolders.filter((f) => f !== folder) })}>
              Remove
            </Button>
          </div>
        ))}
        <div className={styles.folderRow}>
          <Button onClick={() => void addRelocateFolder()}>Add folder…</Button>
        </div>
        {relocateFailure ? <Note failed>{relocateFailure}</Note> : null}
        <Checkbox
          label="Music folder"
          checked={advanced.relocateMusic}
          onChange={(on) => set({ relocateMusic: on })}
        />
        <Checkbox
          label="Movies folder"
          checked={advanced.relocateVideo}
          onChange={(on) => set({ relocateVideo: on })}
        />
        <Checkbox
          label="Desktop"
          checked={advanced.relocateDesktop}
          onChange={(on) => set({ relocateDesktop: on })}
        />
        <Note>
          Auto Relocate looks for a missing track&apos;s file name in these folders and all their subfolders. The first
          folder that holds a file of that name decides, and in it the first such file is taken.
        </Note>
        <Checkbox
          label="Copy found files to a folder"
          checked={advanced.relocateCopy}
          onChange={(on) => {
            if (!on) set({ relocateCopy: false });
            else if (advanced.relocateCopyTo === "") void chooseCopyFolder(true);
            else set({ relocateCopy: true });
          }}
        />
        <div className={styles.folderRow} data-dim={!advanced.relocateCopy || undefined}>
          <span title={advanced.relocateCopyTo}>{advanced.relocateCopyTo || "No folder chosen"}</span>
          <Button onClick={() => void chooseCopyFolder(false)}>Choose folder…</Button>
        </div>
        <Note>
          With this on, Auto Relocate copies each file it finds into that folder and points the track at the copy, so
          the original (on a network share or a mounted cloud drive, say) is read once. A file that is already in the
          folder is used as it is; a different file of the same name gets a number added, and nothing in the folder is
          ever replaced. Undo points the tracks back and leaves the copies where they are.
        </Note>
      </Section>
      {/* Last, as in rekordbox, under the external-drive settings. */}
      <DatabaseManagementSection readOnly={summary?.readOnly ?? false} />
    </>
  );
}

/**
 * rekordbox's Database management: which drive's Master Database the
 * library is. The list is the default drive when it holds a library, then
 * every connected drive holding `PIONEER/Master/master.db` (or
 * `.PIONEER/Master` on HFS), named by volume label (`C:BOOTCAMP` on
 * Windows), and it is greyed out while there is only one; choosing one asks
 * "Are you sure you want to switch Master Database?" and switches
 * (`DetailDatabaseManagement::setup`, `comboBoxChanged`, `selectDrive`)
 * [OBS rekordbox 7.2.11, static analysis; Windows layout observed on
 * chris-win11 2026-10-08]. Its "?" help and Move Database are not built.
 * Here the switch sets rekordbox's
 * own `masterDbDirectory` and the app starts again on the chosen library.
 * Not while rekordbox runs: it puts its own setting back when it quits.
 */
function DatabaseManagementSection({ readOnly }: { readOnly: boolean }) {
  const t = useTranslation();
  const [drives, setDrives] = useState<DatabaseDrive[]>([]);
  const [switching, setSwitching] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    void getBackend()
      .then((backend) => backend.databaseDrives())
      .then((found) => { if (live) setDrives(found); })
      .catch(() => { if (live) setDrives([]); });
    return () => { live = false; };
  }, []);

  const current = drives.find((drive) => drive.current)?.masterDb ?? drives[0]?.masterDb ?? "";
  const choose = async (masterDb: string) => {
    if (masterDb === current) return;
    const backend = await getBackend();
    const sure = await backend.confirm(
      [t("Are you sure you want to switch Master Database?"), t("This operation may require long time.")].join("\n"),
      { yes: t("OK"), no: t("Cancel") },
    );
    if (!sure) return;
    setSwitching(true);
    setFailed(null);
    try {
      await backend.switchLibrary(masterDb);
      setDrives((all) => all.map((drive) => ({ ...drive, current: drive.masterDb === masterDb })));
    } catch {
      // rekordbox says only this; the reason is in the log.
      setFailed(t("Failed to switch Master Database."));
    } finally {
      setSwitching(false);
    }
  };

  return (
    <Section title="Database management">
      <Sub>Select a drive</Sub>
      <Select
        label="Select a drive"
        nested
        value={current}
        choices={drives.map((drive) => ({ value: drive.masterDb, label: drive.name }))}
        preserveChoiceLabels
        disabled={readOnly || switching || drives.length < 2}
        onChange={(masterDb) => { void choose(masterDb); }}
      />
      {failed ? <Note failed>{failed}</Note> : null}
    </Section>
  );
}
