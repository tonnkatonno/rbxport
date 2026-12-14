/**
 * Generate Stems and Remove Stems: their job in the queue, and what they and
 * an export say about the stems (docs/reference/stems.md).
 */
import { getBackend } from "@/ipc/client";
import type { StemProblem, StemsReport, StemsRun, StickStems } from "@/ipc/types";
import type { JobSpec } from "./jobQueue";

type Translate = (text: string, values?: Readonly<Record<string, string | number>>) => string;

/** The stem maker's reasons someone can do something about; any other is told in its own words. */
const WHY: Readonly<Record<string, string>> = {
  rate: "not 44.1 kHz", format: "not MP3, WAV, AIFF or FLAC", length: "over 50 minutes",
  missing: "file missing", space: "no room on the USB",
};
/** Tracks named for each reason; the rest are counted. */
const NAMED = 3;

/** The tracks left without stems, by why. */
function leftOut(problems: readonly StemProblem[], t: Translate): string {
  const tracks = new Map<string, string[]>();
  for (const { title, reason, detail } of problems) {
    const known = WHY[reason];
    const why = known ? t(known) : detail.split("\n")[0] ?? "";
    tracks.set(why, [...(tracks.get(why) ?? []), title.trim()]);
  }
  return [...tracks].map(([why, titles]) =>
    `${titles.slice(0, NAMED).join(", ")}${titles.length > NAMED ? `, +${titles.length - NAMED}` : ""} (${why})`).join("; ");
}

/** What went wrong with the stems of a run. */
function problemLines({ problems, error, stopped }: StemsReport, t: Translate): string[] {
  return [
    ...(problems.length > 0 ? [t("No stems: {tracks}", { tracks: leftOut(problems, t) })] : []),
    ...(stopped ? [t("Stopped before the last track's stems")] : []),
    ...(error ? [error] : []),
  ];
}

/** What an export's summary adds about the stems it carried; nothing when they were all there. */
export function exportedStems(report: StemsReport | null | undefined, t: Translate): string[] {
  if (!report) return [];
  return [...(report.made > 0 ? [t("Stems written: {count}", { count: report.made })] : []), ...problemLines(report, t)];
}

const sentences = (lines: readonly string[]) => lines.map((line) => (/[.!?]$/.test(line) ? line : `${line}.`)).join(" ");
const onSticks = (sticks: readonly StickStems[], t: Translate) =>
  sticks.flatMap(({ name, report }) => problemLines(report, t).map((line) => `${name}: ${line}`));

/** What Generate Stems did, on one line of the status bar. */
export function generatedSummary({ tracks, sticks }: StemsRun, t: Translate): string {
  const holding = sticks.filter(({ report }) => report.ready > 0);
  return sentences([
    t("Stems ready: {count}", { count: tracks.ready }),
    ...holding.map(({ name, report }) => t("On {device}: {count}", { device: name, count: report.ready })),
    // Whatever is on no stick yet gets there with its track.
    ...(tracks.ready > Math.max(0, ...holding.map(({ report }) => report.ready))
      ? [t("Exporting a track to a USB takes its stems along")] : []),
    ...problemLines(tracks, t),
    ...onSticks(sticks, t),
  ]);
}

/** What Remove Stems did. */
export function removedSummary(count: number, sticks: readonly StickStems[], t: Translate): string {
  return sentences([
    t("Tracks whose stems no longer go to USBs: {count}", { count }),
    ...sticks.filter(({ report }) => report.removed > 0)
      .map(({ name, report }) => t("Taken off {device}: {count}", { device: name, count: report.removed })),
    ...onSticks(sticks, t),
  ]);
}

/**
 * The status bar's job for either of them. Separating a long list takes a
 * while, so it has its own lane in the queue and nothing else waits for it.
 * `tell` gets the summary, and whether any track was left out.
 */
export function stemsJob(ids: readonly string[], on: boolean, t: Translate, tell: (text: string, failed: boolean) => void): JobSpec {
  const broke = (reports: readonly StemsReport[]) => reports.some((report) => report.error !== null || report.problems.length > 0);
  if (!on) {
    return {
      label: t("Removing stems"), lane: "stems", stoppable: false,
      run: async () => {
        const sticks = await (await getBackend()).removeStems([...ids]);
        tell(removedSummary(ids.length, sticks, t), broke(sticks.map((stick) => stick.report)));
      },
    };
  }
  return {
    label: t("Generating stems"), lane: "stems",
    run: async ({ signal, update }) => {
      const backend = await getBackend();
      const stop = () => { void backend.cancelStems(); };
      const unsubscribe = backend.onStemsProgress((progress) => {
        update(progress);
        // A Stop that came before the run had started is asked for again.
        if (signal.aborted) stop();
      });
      signal.addEventListener("abort", stop);
      try {
        const run = await backend.generateStems([...ids]);
        tell(generatedSummary(run, t), broke([run.tracks, ...run.sticks.map((stick) => stick.report)]));
      } finally {
        unsubscribe();
      }
    },
  };
}
