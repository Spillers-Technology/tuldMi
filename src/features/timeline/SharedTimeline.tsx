import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { defaultRangeExtractor, useVirtualizer, type Range } from "@tanstack/react-virtual";
import { Button } from "../../components/ui/Button";
import { useConfirm } from "../../components/ui/Confirm";
import { useDebouncedValue } from "../../lib/hooks/useDebounce";
import { requestAudio } from "../../lib/ipc/audio";
import { errorMessage } from "../../lib/ipc/backend";
import { navigate } from "../../lib/router";
import { useBackend, useSettings } from "../../state/hooks";
import { stamp } from "../../lib/time";
import { useHistoryCopy } from "./actions";
import { loadHistoryWindow } from "./copyHistory";
import { TimeRangeCopy } from "./TimeRangeCopy";

interface Clip {
  id: string;
  started: number;
  device: string;
  source: "mic" | "system";
  transcript: string;
}
interface Page { clips: Clip[]; more: boolean }

const FIRST_CLIP_ID = "00000000-0000-0000-0000-000000000000";

function listClips(query: string, before?: number, beforeId?: string) {
  // The shared library requires a UUID with a timestamp cursor, including the first page.
  return invoke<Page>("library_clips", {
    query,
    before,
    beforeId: before === undefined ? undefined : beforeId ?? FIRST_CLIP_ID,
  });
}

function ClipPlayer({ id }: { id: string }) {
  const [url, setUrl] = useState("");
  const [error, setError] = useState("");
  useEffect(() => {
    let active = true;
    let objectUrl = "";
    requestAudio("library_audio", id).then((blob) => {
      if (active) {
        objectUrl = URL.createObjectURL(blob);
        setUrl(objectUrl);
      }
    }).catch((e) => { if (active) setError(errorMessage(e)); });
    return () => { active = false; if (objectUrl) URL.revokeObjectURL(objectUrl); };
  }, [id]);
  if (error) return <p role="alert">{error}</p>;
  return url ? <audio className="mt-3 w-full" controls autoPlay src={url} aria-label="Shared recording"
    onError={() => setError("This recording could not be played.")} /> : <p role="status">Loading audio...</p>;
}

function LibraryList({ query, filterPending, history }: {
  query: string;
  filterPending: boolean;
  history: ReturnType<typeof useHistoryCopy>;
}) {
  const [clips, setClips] = useState<Clip[]>([]);
  const [more, setMore] = useState(false);
  const [busy, setBusy] = useState(true);
  const [error, setError] = useState("");
  const [playing, setPlaying] = useState<string | null>(null);
  const confirm = useConfirm();
  const generation = useRef(0);
  const viewport = useRef<HTMLDivElement>(null);
  const playingIndex = useMemo(() => playing ? clips.findIndex((clip) => clip.id === playing) : -1, [clips, playing]);
  const virtual = useVirtualizer({
    count: clips.length,
    getScrollElement: () => viewport.current,
    getItemKey: useCallback((index: number) => clips[index].id, [clips]),
    estimateSize: () => 132,
    overscan: 4,
    // Recycling the playing row would revoke its object URL and interrupt playback.
    rangeExtractor: useCallback((range: Range) => {
      const indices = defaultRangeExtractor(range);
      if (playingIndex >= 0 && playingIndex < indices[0]) indices.unshift(playingIndex);
      if (playingIndex > indices[indices.length - 1]) indices.push(playingIndex);
      return indices;
    }, [playingIndex]),
  });
  const { busy: copyingHistory, prepared, copyPrepared, copyHistory } = history;

  async function load(older: boolean) {
    const current = ++generation.current;
    const last = older ? clips.at(-1) : undefined;
    setBusy(true);
    setError("");
    try {
      const page = await listClips(query, last?.started, last?.id);
      if (generation.current !== current) return;
      if (!older && viewport.current) viewport.current.scrollTop = 0;
      setClips((prev) => older ? [...prev, ...page.clips] : page.clips);
      setMore(page.more);
    } catch (e) {
      if (generation.current === current) setError(errorMessage(e));
    } finally {
      if (generation.current === current) setBusy(false);
    }
  }

  useEffect(() => {
    void load(false);
    return () => { ++generation.current; };
    // The parent remounts this list for a new search or account configuration.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  async function remove(clip: Clip) {
    if (!await confirm({ title: "Delete shared recording?", message: "This removes this clip and transcript from the shared timeline on every laptop.", confirmLabel: "Delete shared copy", danger: true })) return;
    history.cancelCopy();
    setBusy(true);
    try {
      await invoke("library_delete", { id: clip.id });
      if (playing === clip.id) setPlaying(null);
      setClips((prev) => prev.filter((entry) => entry.id !== clip.id));
      await load(false);
    } catch (e) { setBusy(false); setError(errorMessage(e)); }
  }

  return <>
    <div className="my-3 flex flex-wrap items-center justify-between gap-2">
      <span className="text-sm text-muted" role="status">{busy ? "Loading recordings..." : ""}</span>
      <div className="ml-auto flex flex-wrap items-center gap-1.5">
        <TimeRangeCopy busy={copyingHistory} disabled={busy || filterPending} copyPrepared={prepared ? copyPrepared : undefined} copyWindow={(window, what, request) => copyHistory(async (signal) => {
          const selected = await loadHistoryWindow(window, async (cursor) => {
            const page = await listClips(query, cursor.before, cursor.beforeId);
            return { items: page.clips, more: page.more };
          }, (clip) => ({ startedAt: clip.started, id: clip.id }), signal);
          return selected.filter((clip) => clip.transcript.trim()).map((clip) =>
            `[${stamp(clip.started)}] ${clip.device} · ${clip.source === "mic" ? "Microphone" : "System audio"}: ${clip.transcript.trim()}`
          ).join("\n");
        }, what, request)} />
        <Button variant="ghost" size="sm" disabled={busy} onClick={() => { history.cancelCopy(); void load(false); }}>Refresh</Button>
      </div>
    </div>
    {error && <p role="alert" className="mb-3 text-sm">{error}</p>}
    {!busy && !error && !clips.length && <p className="text-muted">{query ? "No matching transcripts." : "Recordings shared by your laptops will appear here."}</p>}
    <div ref={viewport} className="min-h-0 flex-1 overflow-y-auto overscroll-contain [overflow-anchor:none]">
    <div className="relative" data-virtual-size style={{ height: virtual.getTotalSize() }}>
    {virtual.getVirtualItems().map(({ index, key, start }) => {
      const clip = clips[index];
      const date = new Date(clip.started);
      const newDay = !index || new Date(clips[index - 1].started).toDateString() !== date.toDateString();
      return <div key={key} ref={virtual.measureElement} data-index={index} className="absolute inset-x-0 top-0 flow-root" style={{ transform: `translateY(${start}px)` }}>
        {newDay && <h2 className="mt-5 mb-2 font-display text-xl">{date.toLocaleDateString(undefined, { dateStyle: "long" })}</h2>}
        <article className="border-t border-line-soft py-3">
          <div className="flex flex-wrap items-center gap-2 text-sm text-muted">
            <time dateTime={date.toISOString()}>{date.toLocaleTimeString()}</time>
            <span>{clip.device}</span><span>{clip.source === "mic" ? "Microphone" : "System audio"}</span>
          </div>
          <p className="my-2 whitespace-pre-wrap">{clip.transcript || "No speech transcribed."}</p>
          <Button variant="secondary" size="sm" onClick={() => setPlaying(playing === clip.id ? null : clip.id)}>{playing === clip.id ? "Close player" : "Play"}</Button>
          <Button variant="ghost" size="sm" disabled={busy} onClick={() => void remove(clip)}>Delete shared copy</Button>
          {playing === clip.id && <ClipPlayer id={clip.id} />}
        </article>
      </div>;
    })}
    </div>
    {more && <Button variant="secondary" disabled={busy || filterPending} onClick={() => void load(true)}>Older recordings</Button>}
    </div>
  </>;
}

function SharedLibrary() {
  const [search, setSearch] = useState("");
  const query = useDebouncedValue(search.trim(), 250);
  const history = useHistoryCopy();
  return <>
    <input type="search" value={search} maxLength={200} aria-label="Search shared transcripts" placeholder="Search shared transcripts"
      onChange={(event) => {
        const next = event.target.value;
        if (next.trim() !== search.trim()) history.cancelCopy();
        setSearch(next);
      }} className="w-full rounded-md border border-line bg-sunken px-3 py-2" />
    <LibraryList key={query} query={query} filterPending={search.trim() !== query} history={history} />
  </>;
}

export function SharedTimeline() {
  const backend = useBackend();
  const { settings } = useSettings();
  const config = settings?.remoteTranscription;
  return <section className="min-h-0 flex-1 overflow-y-auto px-6 py-6 text-text">
    <div className="mx-auto flex h-full max-w-3xl flex-col">
      <h1 className="mb-5 font-display text-3xl">Shared timeline</h1>
      {backend.kind === "tauri" && config && config.authentication !== "apiKey" ? (
        <SharedLibrary key={JSON.stringify([config.endpoint, config.issuer, config.clientId])} />
      ) : <>
        <p className="mb-3 text-muted">Choose your Authentik server in the desktop app to see recordings from your laptops.</p>
        <Button variant="secondary" onClick={() => navigate("/settings/transcription")}>Transcription settings</Button>
      </>}
    </div>
  </section>;
}
