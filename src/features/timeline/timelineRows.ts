import { MUSIC_NOTE, type SpeechEvent } from "../../lib/ipc/types";
import { groupSortedTimeline, type Conversation, type TimelineRow } from "../../lib/time";

export function isMusic(ev: SpeechEvent) {
  return ev.status === "empty" && ev.error === MUSIC_NOTE;
}

export interface DaySummary {
  key: string;
  at: number;
  count: number;
  speech: number;
  hours: { mic: number; system: number }[];
}

export interface MusicGroup {
  kind: "music";
  key: string;
  start: number;
  end: number; // exclusive, in store order
  span: number;
  hasAudio: boolean;
  conversation: Conversation;
}

type Row =
  | { kind: "day"; key: string; day: DaySummary }
  | Exclude<TimelineRow, { kind: "day" }>
  | MusicGroup
  | { kind: "event"; key: string; index: number; conversation: Conversation; first: boolean };

/** One pass over grouped history. No segment formatting or per-day filter over the full list. */
export function indexTimeline(events: SpeechEvent[]) {
  const days: DaySummary[] = [];
  const rows: Row[] = [];
  const byId = new Map<string, number>();
  const runs = new Map<string, MusicGroup>();
  const conversations: Conversation[] = [];
  const music: (MusicGroup | undefined)[] = [];
  let day!: DaySummary;
  let peak = 60;
  let latest: Conversation | undefined;
  for (const row of groupSortedTimeline(events)) {
    if (row.kind === "day") {
      day = { key: row.key.slice(2), at: row.at, count: 0, speech: 0,
        hours: Array.from({ length: 24 }, () => ({ mic: 0, system: 0 })) };
      days.push(day);
      rows.push({ kind: "day", key: row.key, day });
      continue;
    }
    rows.push(row);
    if (row.kind !== "conversation") continue;
    const conversation = latest = row.conversation;
    let run: MusicGroup | undefined;
    const clips = conversation.events;
    for (let i = 0; i < clips.length; i++) {
      const ev = clips[i];
      const index = conversations.length;
      conversations.push(conversation);
      byId.set(ev.id, index);
      day.count++;
      day.speech += ev.endedAt - ev.startedAt;
      const hour = day.hours[new Date(ev.startedAt).getHours()];
      hour[ev.source] += (ev.endedAt - ev.startedAt) / 1000;
      peak = Math.max(peak, hour.mic + hour.system);

      if (!isMusic(ev)) run = undefined;
      else if (!run && i + 1 < clips.length && isMusic(clips[i + 1])) {
        run = { kind: "music", key: `m:${ev.id}`, start: index, end: index, span: 0, hasAudio: false, conversation };
        runs.set(run.key, run);
        rows.push(run);
      }
      if (run) {
        run.end++;
        run.hasAudio ||= !!ev.audio;
        run.span = Math.max(run.span, ev.endedAt - events[run.start].startedAt);
      }
      music.push(run);
      rows.push({ kind: "event", key: `e:${ev.id}`, index, first: i === 0 || run?.start === index, conversation });
    }
  }
  return { days, peak, rows, byId, runs, music, conversations, latest };
}

export type TimelineIndex = ReturnType<typeof indexTimeline>;

/** Rebuild layout only when the data or set of opened music runs changes. */
export function layoutRows(model: TimelineIndex, opened: Set<string>) {
  const rows: Row[] = [];
  const dayRows: number[] = [];
  const positions: number[] = [];
  let day = -1;
  for (let i = 0; i < model.rows.length; i++) {
    const row = model.rows[i];
    if (row.kind === "day") dayRows[++day] = rows.length;
    if (row.kind === "event") positions[row.index] = rows.length;
    rows.push(row);
    if (row.kind === "music" && !opened.has(row.key)) i += row.end - row.start;
  }
  const dayAt = (index: number) => {
    let lo = 0, hi = dayRows.length;
    while (lo < hi) {
      const mid = (lo + hi) >>> 1;
      if (dayRows[mid] <= index) lo = mid + 1;
      else hi = mid;
    }
    return Math.max(0, lo - 1);
  };
  return { rows, positions, dayRows, dayAt };
}
