import { describe, expect, it, vi } from "vitest";
import { getBackend } from "@/ipc/client";
import type { StemProblem, StemsReport } from "@/ipc/types";
import { JobQueue } from "./jobQueue";
import { exportedStems, generatedSummary, removedSummary, stemsJob } from "./stems";

const t = (text: string, values?: Readonly<Record<string, string | number>>) =>
  text.replace(/\{(\w+)\}/g, (placeholder, key: string) => String(values?.[key] ?? placeholder));
const report = (change: Partial<StemsReport> = {}): StemsReport =>
  ({ ready: 0, made: 0, removed: 0, problems: [], stopped: false, error: null, ...change });
const problem = (title: string, reason: string, detail = ""): StemProblem => ({ title, reason, detail });

describe("what Generate Stems says", () => {
  it("counts the tracks, and says the stems go along when a track is on no USB", () => {
    expect(generatedSummary({ tracks: report({ ready: 3, made: 1 }), sticks: [] }, t))
      .toBe("Stems ready: 3. Exporting a track to a USB takes its stems along.");
  });

  it("names the USBs they were written to, and stops there when every track is on one", () => {
    const run = { tracks: report({ ready: 3 }), sticks: [{ name: "DJ", report: report({ ready: 3, made: 2 }) }] };
    expect(generatedSummary(run, t)).toBe("Stems ready: 3. On DJ: 3.");
  });

  it("gives each reason once, with the tracks it left out", () => {
    const tracks = report({
      ready: 1,
      problems: [
        problem("A", "rate"), problem("B ", "rate"), problem("C", "rate"), problem("D", "rate"),
        problem("E", "error", "ffprobe: no audio\nmore"), problem("F", "missing"),
      ],
      stopped: true,
    });
    const sticks = [{ name: "DJ", report: report({ ready: 1, problems: [problem("G", "space")], error: "It was pulled." }) }];
    expect(generatedSummary({ tracks, sticks }, t)).toBe([
      "Stems ready: 1.", "On DJ: 1.",
      "No stems: A, B, C, +1 (not 44.1 kHz); E (ffprobe: no audio); F (file missing).",
      "Stopped before the last track's stems.",
      "DJ: No stems: G (no room on the USB).", "DJ: It was pulled.",
    ].join(" "));
  });
});

it("Remove Stems says which USBs gave theirs up", () => {
  expect(removedSummary(2, [{ name: "DJ", report: report({ removed: 1 }) }, { name: "B", report: report() }], t))
    .toBe("Tracks whose stems no longer go to USBs: 2. Taken off DJ: 1.");
});

it("an export says nothing about stems that were all there already", () => {
  expect(exportedStems(report({ ready: 4 }), t)).toEqual([]);
  expect(exportedStems(null, t)).toEqual([]);
  expect(exportedStems(report({ ready: 4, made: 1 }), t)).toEqual(["Stems written: 1"]);
});

describe("stemsJob", () => {
  it("shows how far it is, and Stop keeps the tracks that are done", async () => {
    const queue = new JobQueue();
    const tell = vi.fn();
    const seen: string[] = [];
    queue.subscribe(() => {
      const [job] = queue.getSnapshot();
      if (!job || job.total === 0) return;
      seen.push(`${job.done}/${job.total}`);
      if (job.done === 1 && job.state === "running") queue.stop(job.id);
    });
    queue.add(stemsJob(["1", "2", "3"], true, t, tell));
    await vi.waitFor(() => { expect(tell).toHaveBeenCalled(); });
    expect(seen.slice(0, 2)).toEqual(["0/3", "1/3"]);
    expect(tell.mock.calls[0]?.[0]).toContain("Stopped before the last track's stems.");
    expect(tell.mock.calls[0]?.[1]).toBe(false);
  });

  it("reports tracks left out as a failure, which the status bar shows longer", async () => {
    const backend = await getBackend();
    const run = { tracks: report({ ready: 1, problems: [problem("A", "rate")] }), sticks: [] };
    const generate = vi.spyOn(backend, "generateStems").mockResolvedValue(run);
    const tell = vi.fn();
    new JobQueue().add(stemsJob(["1", "2"], true, t, tell));
    await vi.waitFor(() => { expect(tell).toHaveBeenCalledWith(generatedSummary(run, t), true); });
    generate.mockRestore();
  });

  it("reports a run that could not be done as a failure", async () => {
    const backend = await getBackend();
    const remove = vi.spyOn(backend, "removeStems").mockResolvedValue([{ name: "DJ", report: report({ error: "It was pulled." }) }]);
    const tell = vi.fn();
    new JobQueue().add(stemsJob(["1"], false, t, tell));
    await vi.waitFor(() => { expect(tell).toHaveBeenCalled(); });
    expect(remove).toHaveBeenCalledWith(["1"]);
    expect(tell).toHaveBeenCalledWith("Tracks whose stems no longer go to USBs: 1. DJ: It was pulled.", true);
    remove.mockRestore();
  });
});
