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
  mixed?: boolean;
  transcriptModel?: UpgradeModel | null;
}

export type UpgradeModel = "small" | "large";
export interface UpgradeJob {
  visitId: number;
  model: UpgradeModel;
  chargingOnly: boolean;
  total: number;
  done: number;
  etaMs: number | null;
  state: "waiting" | "working" | "failed";
}

export interface MicTest {
  state: "idle" | "starting" | "recording" | "complete" | "unavailable";
  message: string | null;
  canReplay: boolean;
  canReplaySecond?: boolean;
  channels?: number;
  detectedChannels?: number;
  phone: { name: string; level: number };
  headset: { name: string; level: number };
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
  autoResume?: boolean;
  microphones?: {
    selected: string;
    active: string | null;
    both?: boolean;
    live?: { name: string; label: string; level: number }[];
    options: { id: string; name: string; receiver?: boolean; channels?: number }[];
  };
  micTest?: MicTest;
  error: string | null;
  retentionDays: number;
  playingId: number | null;
  playingVisitId?: number | null;
  visits: Visit[];
  upgrades?: { paused: boolean; charging: boolean; jobs: UpgradeJob[] };
  upgradeModels?: Record<UpgradeModel, Unlocked["model"]>;
}

type Snapshot = Unlocked | { locked: true; message: string | null };
type Action = "unlock" | "lock" | "start" | "startManual" | "pause" | "resume" | "stop" | "download" | "retry"
  | "enableAutoResume" | "disableAutoResume"
  | "listMics" | "selectMic"
  | "startMicTest" | "startReceiverTest" | "stopMicTest" | "clearMicTest" | "replayPhoneMic" | "replayHeadsetMic"
  | "delete" | "retention" | "replay" | "replayVisit" | "stopPlayback" | "copy" | "copyPlain" | "shareTranscript" | "sendDesktop"
  | "downloadSmall" | "downloadLarge" | "upgradeSmall" | "upgradeLarge" | "chargeSmall" | "chargeLarge"
  | "pauseUpgrades" | "playUpgrades" | "retryUpgrade" | "cancelUpgrade";

declare global {
  interface Window {
    TuldMi?: {
      snapshot(): string;
      micTestSnapshot?(): string;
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

  function send(name: Action, arg?: string | number) {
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
