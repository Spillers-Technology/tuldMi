import { useEffect, useState } from "react";

export interface Segment {
  id: number;
  offsetMs: number;
  durationMs: number;
  status: "queued" | "processing" | "failed" | "done";
  text: string | null;
}

export interface Visit {
  id: number;
  startedAt: number;
  endedAt: number | null;
  interrupted: boolean;
  segments: Segment[];
}

export interface Unlocked {
  locked: false;
  model: "missing" | "downloading" | "ready";
  message: string | null;
  mic: boolean;
  notifications: boolean;
  platform?: "ios";
  phoneTransfer?: boolean;
  sendingVisit?: boolean;
  state: "idle" | "starting" | "recording" | "paused" | "stopping";
  elapsedMs: number;
  error: string | null;
  retentionDays: number;
  playingId: number | null;
  visits: Visit[];
}

type Snapshot = Unlocked | { locked: true; message: string | null };
type Action = "unlock" | "lock" | "start" | "pause" | "resume" | "stop" | "download" | "retry"
  | "delete" | "retention" | "replay" | "stopPlayback" | "copy" | "copyPlain" | "sendDesktop";

declare global {
  interface Window {
    TuldMi?: {
      snapshot(): string;
      action(name: Action, arg: string): void;
      lockedScreenReady?(): void;
    };
  }
}

const locked: Snapshot = { locked: true, message: null };
const unavailable: Snapshot = {
  locked: true,
  message: "Visit controls unavailable. Reopen tuldMi to reconnect with the recorder.",
};

// Native state is authoritative, including permission changes and notification controls.
// Never persist a snapshot, a search string or a draft in web storage.
export function useVisits() {
  const [data, setData] = useState<Snapshot>(locked);
  useEffect(() => {
    if (data.locked && !document.hidden) window.TuldMi?.lockedScreenReady?.();
  }, [data]);
  function read() {
    if (document.hidden) {
      setData(locked);
      return;
    }
    try {
      const next: Snapshot = JSON.parse(window.TuldMi!.snapshot());
      setData(next.locked === false ? next : { locked: true, message: next.message });
    } catch {
      setData(unavailable);
    }
  }

  useEffect(() => {
    read();
    const timer = window.setInterval(read, 1000);
    document.addEventListener("visibilitychange", read);
    return () => {
      clearInterval(timer);
      document.removeEventListener("visibilitychange", read);
    };
  }, []);

  function send(name: Action, arg?: number) {
    if (document.hidden) return;
    try {
      window.TuldMi!.action(name, arg === undefined ? "" : String(arg));
      if (name === "lock") setData(locked);
      else read();
    } catch {
      setData(unavailable);
    }
  }
  return { data, send };
}
export type Send = ReturnType<typeof useVisits>["send"];
