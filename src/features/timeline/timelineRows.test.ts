import { describe, expect, it } from "vitest";
import { MUSIC_NOTE, type SpeechEvent } from "../../lib/ipc/types";
import { indexTimeline, layoutRows } from "./timelineRows";

const start = new Date(2026, 5, 14, 9).getTime();
function clip(i: number, music = false): SpeechEvent {
  return {
    id: String(i), startedAt: start + i * 1000, endedAt: start + i * 1000 + 750,
    source: "mic", status: music ? "empty" : "done", error: music ? MUSIC_NOTE : null,
    speaker: null, sessionId: "s", audio: null, audioExpired: false, segments: [], language: null, modelId: null,
  };
}

describe("virtual timeline layout", () => {
  it("addresses clips independently inside a long conversation and an opened music run", () => {
    const events = Array.from({ length: 10_000 }, (_, i) => clip(i, i >= 50 && i < 9000));
    const model = indexTimeline(events);
    expect(model.latest?.events).toHaveLength(events.length);
    const run = model.music[5000]!;
    expect(run.end - run.start).toBe(8950);
    expect(run.span).toBe(8_949_750);
    const closed = layoutRows(model, new Set());
    expect(closed.rows).toHaveLength(1053);
    expect(closed.positions[5000]).toBeUndefined();
    expect(closed.rows[closed.positions[9000]].key).toBe("e:9000");
    const open = layoutRows(model, new Set([run.key]));
    expect(open.rows).toHaveLength(10003);
    expect(open.rows[open.positions[5000]].key).toBe("e:5000");
    expect(open.rows[open.positions[9000]].key).toBe("e:9000");
    expect(model.days[0].count).toBe(events.length);
    expect(model.days[0].speech).toBe(7_500_000);
  });

  it("maps every row to its day, including gaps, without reading the DOM", () => {
    const model = indexTimeline([clip(0), clip(300), clip(86400), clip(86401)]);
    const layout = layoutRows(model, new Set());
    expect(layout.dayRows).toEqual([0, 6]);
    expect(layout.dayAt(3)).toBe(0);
    expect(layout.dayAt(6)).toBe(1);
    expect(layout.dayAt(layout.rows.length - 1)).toBe(1);
    expect(model.days.map((day) => day.hours[9].mic)).toEqual([1.5, 1.5]);
  });
});
