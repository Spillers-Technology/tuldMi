import { Fragment, useEffect, useRef, useState } from "react";
import * as Dialog from "@radix-ui/react-dialog";
import {
  ArrowLeft, Check, ChevronRight, CircleAlert, Copy, Download, Fingerprint, HardDrive,
  Lock, Mic, Pause, Play, Search, ShieldCheck, Square, Trash2, X,
} from "lucide-react";
import { Logo } from "../../src/components/shell/Logo";
import { clockSeconds, dayKey, dayLabel, mediaTime, stamp } from "../../src/lib/time";
import { useVisits } from "./bridge";
import type { Segment, Send, Unlocked, Visit } from "./bridge";

export function App() {
  const { data, send } = useVisits();
  return (
    <main>
      <header>
        <Logo size={32} /><strong>tuldMi</strong>
        <span className="badge">Synthetic only</span>
        {!data.locked && <button aria-label="Lock visits" className="icon" onClick={() => send("lock")}><Lock /></button>}
      </header>
      {data.message && <p className="notice" role="status">{data.message}</p>}
      {data.locked ? <Welcome send={send} /> : <Journal data={data} send={send} />}
    </main>
  );
}

function Welcome({ send }: { send: Send }) {
  return (
    <section className="welcome">
      <div className="eyebrow">Android engineering preview</div>
      <h1>Your visits,<br /><em>remembered.</em></h1>
      <p>Try a fictional conversation from microphone to transcript. Never record real clients or personal details.</p>
      <ul>
        <li><Mic /><div><b>Get permission first</b>
          Ask everyone before you start. Recording can continue with the screen off. Use the notification to pause or stop.</div></li>
        <li><HardDrive /><div><b>Transcribe on this phone</b>
          Download the English model once, then work offline. Visits stay on this device until they expire or you delete them.</div></li>
        <li><ShieldCheck /><div><b>Keep control of your notes</b>
          Unlock to view, play or copy. Locking visits leaves recording controls in the notification. Nothing is submitted automatically.</div></li>
      </ul>
      <button className="primary wide" onClick={() => send("unlock")}><Fingerprint />Unlock visits</button>
    </section>
  );
}

function Model({ model, send }: { model: Unlocked["model"]; send: Send }) {
  if (model === "ready") return <p className="ready"><Check />Whisper tiny.en · Ready offline</p>;
  return (
    <section className="panel">
      <h2>Offline transcription</h2>
      <p>Whisper tiny.en · English · 75 MB</p>
      <p>Speech waits in the queue until the download is verified. Only the model needs internet access.</p>
      {model === "downloading" ? <p role="status"><progress aria-label="Downloading model" />Downloading and verifying…</p>
        : <button className="secondary wide" onClick={() => send("download")}><Download />Download model</button>}
    </section>
  );
}

function Recorder({ data, send }: { data: Unlocked; send: Send }) {
  if (data.state === "idle") return (
    <Dialog.Root>
      <Dialog.Trigger asChild>
        <button className="primary"><Mic />New visit</button>
      </Dialog.Trigger>
      <Dialog.Portal>
        <Dialog.Overlay className="overlay" />
        <Dialog.Content className="sheet">
          <Dialog.Title>Start a synthetic visit?</Dialog.Title>
          <Dialog.Description>
            Confirm that everyone agrees to be recorded and all details are fictional.
            Only the phone microphone is recorded. Use the notification to pause or stop, even while locked.
          </Dialog.Description>
          {(!data.mic || !data.notifications) && <p>
            Allow {(!data.mic && !data.notifications) ? "microphone access and notifications" : !data.mic ? "microphone access" : "notifications"} to begin.
            If Android no longer asks, allow access in Settings → Apps → tuldMi Preview.
          </p>}
          {data.model !== "ready" && <p>Transcription waits for the English model.</p>}
          <Dialog.Close asChild>
            <button className="primary wide" onClick={() => send("start")}>Consent confirmed · Start</button>
          </Dialog.Close>
          <Dialog.Close asChild><button className="wide">Cancel</button></Dialog.Close>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );

  const state = data.state;
  return (
    <section className="recorder">
      <div className="row">
        <b role="status" className={state}><i />{{ starting: "Starting…", recording: "Recording", paused: "Paused", stopping: "Stopping…" }[state]}</b>
        <time>{mediaTime(data.elapsedMs)}</time>
      </div>
      <small>Visit time includes pauses</small>
      {state !== "stopping" && <div className="row controls">
        {state === "recording" && <button className="secondary" onClick={() => send("pause")}><Pause />Pause</button>}
        {state === "paused" && <button className="secondary" onClick={() => send("resume")}><Mic />Resume</button>}
        <button className="stop" onClick={() => send("stop")}><Square fill="currentColor" />Stop visit</button>
      </div>}
    </section>
  );
}

function Retention({ days, send }: { days: number; send: Send }) {
  const [choice, setChoice] = useState(days);
  return (
    <Dialog.Root onOpenChange={() => setChoice(days)}>
      <Dialog.Trigger asChild>
        <button className="retention"><HardDrive />Keep visits {days ? "for " + days + (days === 1 ? " day" : " days") : "until deleted"}<ChevronRight /></button>
      </Dialog.Trigger>
      <Dialog.Portal>
        <Dialog.Overlay className="overlay" />
        <Dialog.Content className="sheet">
          <Dialog.Title>Visit retention</Dialog.Title>
          <Dialog.Description>
            Expiry removes audio and transcripts together. Cleanup runs when you open the app or change this setting.
            Visits with waiting or failed jobs stay until transcription finishes or you delete them.
          </Dialog.Description>
          <label>Keep visits
            <select value={choice} onChange={e => setChoice(Number(e.target.value))}>
              <option value="1">1 day</option>
              <option value="7">7 days</option>
              <option value="30">30 days</option>
              <option value="0">Until deleted</option>
            </select>
          </label>
          {choice !== 0 && choice !== days && <p>Saving can permanently delete older visits now.</p>}
          <Dialog.Close asChild>
            <button className="primary wide" disabled={choice === days} onClick={() => send("retention", choice)}>Save retention</button>
          </Dialog.Close>
          <Dialog.Close asChild><button className="wide">Cancel</button></Dialog.Close>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

function queue(segments: Segment[]) {
  const count = (status: Segment["status"]) => segments.filter(s => s.status === status).length;
  const queued = count("queued"), failed = count("failed"), processing = count("processing");
  return [
    processing && processing + " processing",
    queued && queued + " queued",
    failed && failed + " failed",
  ].filter(Boolean).join(" · ");
}

function Preview({ text, query }: { text: string; query: string }) {
  if (!query) return text;
  const index = text.toLowerCase().indexOf(query.toLowerCase());
  if (index < 0) return text;
  const before = text.slice(0, index);
  return <>
    {before.length > 36 ? "…" + before.slice(-36) : before}
    <mark>{text.slice(index, index + query.length)}</mark>{text.slice(index + query.length)}
  </>;
}

function History({ visits, search, open }: { visits: Visit[]; search: string; open: (id: number) => void }) {
  const matches = visits.map(visit => ({
    visit,
    snippet: visit.segments.find(s => s.text && s.text.toLowerCase().includes(search.toLowerCase()))?.text,
  })).filter(item => !search || item.snippet);
  if (!matches.length) return <div className="empty">
    <h2>{search ? "No matches" : "No visits yet"}</h2>
    <p>{search ? "Try a shorter phrase or check the transcription queue." : "Start a synthetic visit to see speech and transcripts here."}</p>
  </div>;

  return matches.map(({ visit, snippet }, index) => {
    const day = dayLabel(visit.startedAt);
    const backlog = queue(visit.segments);
    return <Fragment key={visit.id}>
      {(!index || dayKey(matches[index - 1].visit.startedAt) !== dayKey(visit.startedAt)) &&
        <h2 className="date">{day.title}<small>{day.detail}</small></h2>}
      <button className="entry" onClick={() => open(visit.id)}>
        <span>
          <time>{clockSeconds(visit.startedAt)}</time>
          <small> · {visit.interrupted ? "Interrupted" : visit.endedAt == null ? "In progress" : mediaTime(visit.endedAt - visit.startedAt)}</small>
          <span className="preview">{snippet
            ? <Preview text={snippet} query={search} />
            : backlog ? "No transcript yet" : visit.segments.length ? "No words recognized" : "No speech saved"}</span>
          <small>{backlog || (snippet && "Transcribed")}</small>
        </span>
        <ChevronRight />
      </button>
    </Fragment>;
  });
}

function DeleteVisit({ visit, send }: { visit: Visit; send: Send }) {
  return (
    <Dialog.Root>
      <Dialog.Trigger asChild><button className="danger wide"><Trash2 />Delete visit</button></Dialog.Trigger>
      <Dialog.Portal>
        <Dialog.Overlay className="overlay" />
        <Dialog.Content className="sheet">
          <Dialog.Title>Delete this visit?</Dialog.Title>
          <Dialog.Description>
            This permanently removes the audio and transcript for {stamp(visit.startedAt)}.
            {queue(visit.segments) && " Unfinished transcription jobs will also be lost."}
          </Dialog.Description>
          <Dialog.Close asChild><button className="secondary wide">Cancel</button></Dialog.Close>
          <Dialog.Close asChild>
            <button className="stop wide" onClick={() => send("delete", visit.id)}>Delete permanently</button>
          </Dialog.Close>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

function Detail({ visit, data, send, search }: { visit: Visit; data: Unlocked; send: Send; search: string }) {
  const [plain, setPlain] = useState(false);
  const timeline = useRef<HTMLOListElement>(null);
  useEffect(() => {
    if (search) timeline.current?.querySelector(".match")?.scrollIntoView?.({ block: "center" });
  }, [search]);
  const backlog = queue(visit.segments);
  const finished = visit.endedAt != null || visit.interrupted;
  const canCopy = finished && !backlog && visit.segments.some(s => s.text?.trim());
  return (
    <section>
      <h1>Visit transcript</h1>
      <time>{stamp(visit.startedAt)} · {visit.interrupted ? "Interrupted" : visit.endedAt == null ? "In progress" : "Stopped " + clockSeconds(visit.endedAt)}</time>
      {visit.interrupted && <p className="notice">Recording was interrupted. The last audio may be missing.</p>}
      <p>Speakers unidentified. Check the words against the audio before using them.</p>
      {canCopy && <div className="panel">
        <button className="primary wide" onClick={() => send(plain ? "copyPlain" : "copy", visit.id)}><Copy />Copy whole visit</button>
        <label className="check"><input type="checkbox" checked={plain} onChange={e => setPlain(e.target.checked)} />Plain text without timestamps</label>
        <small>Other apps may read the clipboard. Paste only into an approved tool, clear the clipboard and review every drafted note.</small>
      </div>}
      {backlog && <p className="notice">{backlog}. Copy is available after transcription finishes.</p>}
      {data.state !== "idle" && <p>Stop recording before playback.</p>}
      {!visit.segments.length && <p>No speech saved.</p>}
      <ol className="timeline" ref={timeline}>
        {visit.segments.map(s => {
          const playing = data.playingId === s.id;
          const matched = search && s.text?.toLowerCase().includes(search.toLowerCase());
          return <li key={s.id} className={matched ? "match" : ""}>
            <div className="row">
              <time>{clockSeconds(visit.startedAt + s.offsetMs)} · +{mediaTime(s.offsetMs)}</time>
              <button
                className="secondary" disabled={data.state !== "idle"}
                onClick={() => playing ? send("stopPlayback") : send("replay", s.id)}
              >
                {playing ? <><Square />Stop</> : <><Play />Play</>} {mediaTime(s.durationMs)}
              </button>
            </div>
            {s.status === "done"
              ? <p>{s.text?.trim() || "No words recognized"}</p>
              : <small>{{ queued: "Queued", processing: "Transcribing…", failed: "Transcription failed" }[s.status]}</small>}
          </li>;
        })}
      </ol>
      {finished && <DeleteVisit visit={visit} send={send} />}
    </section>
  );
}

function Journal({ data, send }: { data: Unlocked; send: Send }) {
  const [search, setSearch] = useState("");
  const [selected, setSelected] = useState<number | null>(null);
  const visits = [...data.visits].sort((a, b) => b.startedAt - a.startedAt);
  const visit = visits.find(v => v.id === selected);
  const idle = data.state === "idle";
  const failed = visits.some(v => v.segments.some(s => s.status === "failed"));

  useEffect(() => {
    if (!visit && selected != null) setSelected(null);
  }, [selected, visit]);

  return (
    <>
      {data.error && <p role="alert" className="notice"><CircleAlert />{data.error}</p>}
      {!idle && <Recorder data={data} send={send} />}
      {visit ? <button className="back" onClick={() => {
        if (data.playingId != null) send("stopPlayback");
        setSelected(null);
      }}><ArrowLeft />All visits</button> :
        <div className="row title"><h1>Visits</h1>{idle && <Recorder data={data} send={send} />}</div>}
      {(!visit || data.model !== "ready") && <Model model={data.model} send={send} />}
      {failed && data.model === "ready" &&
        <button className="secondary wide" onClick={() => send("retry")}>Retry failed transcripts</button>}
      {visit ? <Detail key={visit.id} visit={visit} data={data} send={send} search={search.trim()} /> :
        <>
          <label className="search">
            <Search />
            <input type="search" value={search} onChange={e => setSearch(e.target.value)}
              aria-label="Search transcripts" placeholder="Search transcripts" autoComplete="off" autoCorrect="off"
              spellCheck={false} autoCapitalize="off" />
            {search && <button className="icon" aria-label="Clear search" onClick={() => setSearch("")}><X /></button>}
          </label>
          <History visits={visits} search={search.trim()} open={id => {
            setSelected(id);
            window.scrollTo(0, 0);
          }} />
          <Retention days={data.retentionDays} send={send} />
        </>}
    </>
  );
}
