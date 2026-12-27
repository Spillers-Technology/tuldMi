import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from "react";
import type { ReactNode } from "react";
import type { Backend } from "../lib/ipc/backend";
import type { SpeechEvent } from "../lib/ipc/types";
import { useBackend } from "./hooks";

export type Availability =
  | { ok: true }
  | { ok: false; reason: "demo" | "expired" | "notKept" | "pending"; message: string };

export function audioAvailability(ev: SpeechEvent, backend: Backend): Availability {
  if (ev.audio && !ev.audioExpired) return { ok: true };
  if (backend.kind === "demo" && !ev.audioExpired)
    return { ok: false, reason: "demo", message: "Demo events have no recordings" };
  if (ev.audioExpired)
    return { ok: false, reason: "expired", message: "Audio removed under your retention setting — transcript kept" };
  return { ok: false, reason: "notKept", message: "Audio wasn't kept for this event" };
}

/** A pause() racing a pending play() rejects with AbortError — that is not a failure. */
function playErrorMessage(e: unknown): string | null {
  if (e instanceof DOMException && e.name === "AbortError") return null;
  if (e instanceof DOMException && e.name === "NotAllowedError") return "Playback was blocked. Press Play to start.";
  return "This recording couldn't be played.";
}

export const SPEEDS = [0.75, 1, 1.25, 1.5, 2] as const;

interface PlayerApi {
  eventId: string | null;
  playing: boolean;
  rate: number;
  currentMs: number;
  durationMs: number;
  error: string | null;
  /** Load (and optionally start) an event's audio. */
  play(ev: SpeechEvent, atMs?: number): void;
  toggle(ev?: SpeechEvent): void;
  pause(): void;
  seekFraction(f: number): void;
  setRate(r: number): void;
  stop(): void;
  /** Smooth position for canvases (reads the media element directly). */
  getProgress(): number;
}

const Ctx = createContext<PlayerApi | null>(null);

interface Playback {
  id: string;
  loading: boolean;
  durationMs: number;
  positionMs: number;
  seekMs?: number;
  media?: {
    audio: HTMLAudioElement;
    url: string;
    listeners: AbortController;
    attempt?: Promise<void>;
  };
}

function releaseMedia(playback: Playback) {
  playback.loading = false;
  const media = playback.media;
  playback.media = undefined;
  if (!media) return;
  const { audio, listeners, url } = media;
  listeners.abort();
  audio.pause();
  audio.removeAttribute("src");
  audio.load();
  URL.revokeObjectURL(url);
}

export function PlayerProvider({ children }: { children: ReactNode }) {
  const backend = useBackend();
  const active = useRef<Playback | null>(null);
  const speed = useRef(1);
  const [eventId, setEventId] = useState<string | null>(null);
  const [playing, setPlaying] = useState(false);
  const [rate, setRateState] = useState(1);
  const [currentMs, setCurrentMs] = useState(0);
  const [durationMs, setDurationMs] = useState(0);
  const [error, setError] = useState<string | null>(null);

  const release = useCallback(() => {
    const playback = active.current;
    active.current = null;
    if (playback) releaseMedia(playback);
  }, []);

  const stop = useCallback(() => {
    release();
    setEventId(null);
    setPlaying(false);
    setCurrentMs(0);
    setDurationMs(0);
    setError(null);
  }, [release]);

  useEffect(() => {
    const deleted = backend.on("tuldmi://event-deleted", (id) => {
      if (active.current?.id === id) stop();
    });
    const updated = backend.on("tuldmi://event-upserted", (event) => {
      if (active.current?.id === event.id && (!event.audio || event.audioExpired)) stop();
    });
    return () => {
      deleted();
      updated();
      release();
    };
  }, [backend, release, stop]);

  const startMedia = useCallback((playback: Playback) => {
    const media = playback.media;
    if (!media) return;
    setError(null);
    const attempt = media.audio.play();
    media.attempt = attempt;
    void attempt.catch((e: unknown) => {
      if (playback.media !== media || media.attempt !== attempt) return;
      const message = playErrorMessage(e);
      if (!message) return;
      if (!(e instanceof DOMException && e.name === "NotAllowedError")) releaseMedia(playback);
      setPlaying(false);
      setError(message);
    });
  }, []);

  const seek = useCallback((playback: Playback, atMs: number) => {
    const positionMs = Math.max(0, Math.min(playback.durationMs, atMs));
    const audio = playback.media?.audio;
    if (audio) audio.currentTime = positionMs / 1000;
    else playback.seekMs = positionMs;
    playback.positionMs = positionMs;
    setCurrentMs(positionMs);
  }, []);

  const play = useCallback((ev: SpeechEvent, atMs?: number) => {
    if (typeof Audio === "undefined" || !audioAvailability(ev, backend).ok) return;
    const current = active.current;
    if (current?.id === ev.id && (current.loading || current.media)) {
      if (atMs != null) seek(current, atMs);
      if (current.media) startMedia(current);
      return;
    }

    release();
    const playback: Playback = {
      id: ev.id,
      loading: true,
      durationMs: ev.audio?.durationMs ?? 0,
      positionMs: 0,
    };
    active.current = playback;
    setEventId(ev.id);
    setDurationMs(playback.durationMs);
    setCurrentMs(0);
    setPlaying(false);
    setError(null);
    if (atMs != null) seek(playback, atMs);

    void backend.playbackAudio(ev.id).then((blob) => {
      if (active.current !== playback || !playback.loading) return;
      const audio = new Audio();
      const listeners = new AbortController();
      const url = URL.createObjectURL(blob);
      playback.media = { audio, url, listeners };
      playback.loading = false;
      const options = { signal: listeners.signal };
      const onTime = () => {
        playback.positionMs = audio.currentTime * 1000;
        setCurrentMs(playback.positionMs);
      };
      const onPlayPause = () => setPlaying(!audio.paused);
      audio.addEventListener("timeupdate", onTime, options);
      audio.addEventListener("play", onPlayPause, options);
      audio.addEventListener("pause", onPlayPause, options);
      audio.addEventListener("loadedmetadata", () => {
        if (!Number.isFinite(audio.duration)) return;
        playback.durationMs = audio.duration * 1000;
        setDurationMs(playback.durationMs);
      }, options);
      audio.addEventListener("ended", () => {
        onTime();
        playback.seekMs = undefined;
        releaseMedia(playback);
        setPlaying(false);
      }, options);
      audio.addEventListener("error", () => {
        releaseMedia(playback);
        setPlaying(false);
        setError("This recording couldn't be played.");
      }, options);
      audio.preload = "metadata";
      audio.src = url;
      audio.playbackRate = speed.current;
      if (playback.seekMs != null) seek(playback, playback.seekMs);
      startMedia(playback);
    }).catch(() => {
      if (active.current !== playback || (!playback.loading && !playback.media)) return;
      releaseMedia(playback);
      setPlaying(false);
      setError("This recording couldn't be loaded.");
    });
  }, [backend, release, seek, startMedia]);

  const pause = useCallback(() => {
    const playback = active.current;
    if (!playback) return;
    playback.loading = false;
    if (playback.media) {
      playback.media.attempt = undefined;
      playback.media.audio.pause();
    }
    setPlaying(false);
  }, []);

  const toggle = useCallback(
    (ev?: SpeechEvent) => {
      const playback = active.current;
      if (ev && ev.id !== playback?.id) return play(ev);
      if (!playback) return;
      if (playback.loading) return;
      const audio = playback.media?.audio;
      if (!audio) {
        if (ev) play(ev, playback.seekMs);
      } else if (audio.paused) startMedia(playback);
      else pause();
    },
    [pause, play, startMedia],
  );

  const seekFraction = useCallback((f: number) => {
    const playback = active.current;
    if (playback) seek(playback, f * playback.durationMs);
  }, [seek]);

  const setRate = useCallback((r: number) => {
    speed.current = r;
    setRateState(r);
    const audio = active.current?.media?.audio;
    if (audio) audio.playbackRate = r;
  }, []);

  const getProgress = useCallback(() => {
    const playback = active.current;
    if (!playback || !playback.durationMs) return 0;
    const audio = playback.media?.audio;
    return (audio ? audio.currentTime * 1000 : playback.positionMs) / playback.durationMs;
  }, []);

  const api = useMemo(
    () => ({ eventId, playing, rate, currentMs, durationMs, error, play, toggle, pause, seekFraction, setRate, stop, getProgress }),
    [eventId, playing, rate, currentMs, durationMs, error, play, toggle, pause, seekFraction, setRate, stop, getProgress],
  );
  return <Ctx.Provider value={api}>{children}</Ctx.Provider>;
}

export function usePlayer(): PlayerApi {
  const c = useContext(Ctx);
  if (!c) throw new Error("PlayerProvider missing");
  return c;
}
