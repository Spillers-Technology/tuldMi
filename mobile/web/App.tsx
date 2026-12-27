import { Fragment, useEffect, useRef, useState } from "react";
import * as Dialog from "@radix-ui/react-dialog";
import {
  ArrowLeft, Check, ChevronRight, CircleAlert, Copy, Download, Fingerprint, HardDrive,
  Lock, Mic, Pause, Play, QrCode, Search, ShieldCheck, Square, Trash2, X,
} from "lucide-react";
import { Logo } from "../../src/components/shell/Logo";
import { clockSeconds, dayKey, dayLabel, mediaTime, stamp } from "../../src/lib/time";
import { useVisits } from "./bridge";
import type { MicTest, Segment, Send, Unlocked, UpgradeModel, Visit } from "./bridge";

export function App() {
  const { data, send } = useVisits();
  return (
    <main>
      <header>
        <Logo size={32} /><strong>tuldMi</strong>
        <span className="badge">Alpha</span>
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
      <h1>Your conversations, <br /><em>remembered.</em></h1>
      <p>Search for a phrase, replay the moment or copy the whole transcript into your notes.</p>
      <ul>
        <li><Mic /><div><b>Record with the screen off</b>
          Open tuldMi to pause or stop.</div></li>
        <li><HardDrive /><div><b>Transcribe offline</b>
          Download the English model once. Your phone does the rest.</div></li>
        <li><ShieldCheck /><div><b>Choose what to keep</b>
          Set how long visits stay on your phone or delete them anytime.</div></li>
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
  const [autoResume, setAutoResume] = useState(data.autoResume !== false);
  const [labels, setLabels] = useState(["", ""]);
  const mic = data.microphones?.selected;
  const dual = mic === "both" || mic?.startsWith("stereo:");
  if (data.state === "idle") return (
    <Dialog.Root onOpenChange={open => {
      if (open) {
        setAutoResume(data.autoResume !== false);
        setLabels(["", ""]);
        if (data.microphones) send("listMics");
      }
    }}>
      <Dialog.Trigger asChild>
        <button className="primary"><Mic />New visit</button>
      </Dialog.Trigger>
      <Dialog.Portal>
        <Dialog.Overlay className="overlay" />
        <Dialog.Content className="sheet">
          <Dialog.Title>Start recording?</Dialog.Title>
          <Dialog.Description>
            Confirm everyone agrees to be recorded. {data.platform === "ios"
              ? "Open tuldMi to pause or stop."
              : "You can pause or stop from the notification, even while locked."}
          </Dialog.Description>
          <MicrophonePicker data={data} send={send} />
          {dual && <div className="microphone-picker">
            <label>{mic === "both" ? "Phone input name (optional)" : "Left input name (optional)"}
              <input value={labels[0]} maxLength={48} onChange={event => setLabels([event.target.value, labels[1]])} /></label>
            <label>{mic === "both" ? "Headset input name (optional)" : "Right input name (optional)"}
              <input value={labels[1]} maxLength={48} onChange={event => setLabels([labels[0], event.target.value])} /></label>
            <p>Both inputs contribute to the saved visit.</p>
          </div>}
          <label className="check"><input type="checkbox" checked={autoResume} onChange={event => setAutoResume(event.target.checked)} />Resume automatically when the microphone is available again</label>
          {(!data.mic || !data.notifications) && <p>
            Allow {(!data.mic && !data.notifications) ? "microphone access and notifications" : !data.mic ? "microphone access" : "notifications"} to begin.
            If prompted, allow access for tuldMi in your phone’s Settings.
          </p>}
          {data.model !== "ready" && <p>Transcription waits for the English model.</p>}
          <Dialog.Close asChild>
            <button className="primary wide" onClick={() => send(autoResume ? "start" : "startManual", dual ? JSON.stringify(labels) : undefined)}>
              {dual ? "Confirm both mics and start" : "Confirm and start"}
            </button>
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
      {state === "recording" && (data.microphones?.live?.length ? <div className="microphone-picker">
        {data.microphones.live.map((input, index) => <label key={index}>{input.label ? `${input.label} · ${input.name}` : input.name}
          {data.microphones!.live!.length > 1 && <meter min={0} max={1} value={input.level} aria-label={`${input.name} level`} />}</label>)}
      </div> : data.microphones?.active && <p className="input-in-use"><Mic />{data.microphones.active}</p>)}
      {state === "paused" && <MicrophonePicker data={data} send={send} />}
      {state !== "stopping" && data.autoResume !== undefined &&
        <label className="check"><input type="checkbox" checked={data.autoResume}
          onChange={event => send(event.target.checked ? "enableAutoResume" : "disableAutoResume")} />Auto-resume after interruptions</label>}
      {state !== "stopping" && <div className="row controls">
        {state === "recording" && <button className="secondary" onClick={() => send("pause")}><Pause />Pause</button>}
        {state === "paused" && <button className="secondary" onClick={() => send("resume")}><Mic />Resume</button>}
        <button className="stop" onClick={() => send("stop")}><Square fill="currentColor" />Stop visit</button>
      </div>}
    </section>
  );
}

function MicrophonePicker({ data, send }: { data: Unlocked; send: Send }) {
  const microphones = data.microphones;
  if (!microphones) return null;
  const { selected, options } = microphones;
  const stereo = options.filter(option => option.receiver && option.channels !== 1);
  const disconnected = selected !== "system" && selected !== "both" && !options.some(option => option.id === selected)
    && !stereo.some(option => `stereo:${option.id}` === selected);
  return <div className="microphone-picker">
    <label>Microphone<select value={selected} onChange={event => send("selectMic", event.target.value)}>
      <option value="system">System default</option>
      {microphones.both && <option value="both">Both mics · phone and headset</option>}
      {disconnected && <option value={selected} disabled>Selected microphone unavailable</option>}
      {options.map(option => <option key={option.id} value={option.id}>{option.name}</option>)}
      {stereo.map(option => <option key={`stereo:${option.id}`} value={`stereo:${option.id}`}>{option.name} · Both channels</option>)}
    </select></label>
    <button className="secondary" onClick={() => send("listMics")}>Refresh microphones</button>
  </div>;
}

function DualMicTest({ data, send }: { data: Unlocked; send: Send }) {
  const [open, setOpen] = useState(false);
  const [meters, setMeters] = useState<MicTest | null>(null);
  const [receiver, setReceiver] = useState(false);
  const [receiverId, selectReceiver] = useState("system");
  const [left, setLeft] = useState("");
  const [right, setRight] = useState("");
  useEffect(() => {
    if (!open || !window.TuldMi?.micTestSnapshot) return;
    const timer = window.setInterval(() => {
      if (document.hidden) return;
      try { setMeters(JSON.parse(window.TuldMi?.micTestSnapshot?.() ?? "null")); }
      catch { setMeters(null); }
    }, 150);
    return () => window.clearInterval(timer);
  }, [open]);
  const test = meters ?? data.micTest;
  if (!test) return null;
  const testing = test.state === "starting" || test.state === "recording";
  const hasRight = !receiver || test.channels !== 1;
  const receivers = data.microphones?.options.filter(option => option.receiver) ?? [];
  return <Dialog.Root open={open} onOpenChange={next => {
    setOpen(next);
    if (!next) { setMeters(null); setLeft(""); setRight(""); send("clearMicTest"); }
    else if (data.microphones) send("listMics");
  }}>
    <Dialog.Trigger asChild><button className="secondary wide">Test microphone inputs</button></Dialog.Trigger>
    <Dialog.Portal>
      <Dialog.Overlay className="overlay" />
      <Dialog.Content className="sheet">
        <Dialog.Title>Microphone input test</Dialog.Title>
        <Dialog.Description>Make sure everyone agrees to this test. Speak into each microphone in turn, then overlap briefly. Closing the test clears its audio.</Dialog.Description>
        <label>Inputs<select disabled={testing} value={receiver ? "receiver" : "headset"} onChange={event => {
          setReceiver(event.target.value === "receiver"); setMeters(null); send("clearMicTest");
        }}><option value="headset">Phone and headset</option><option value="receiver">USB or Lightning receiver</option></select></label>
        {receiver && <>
          <label>Receiver<select disabled={testing} value={receiverId} onChange={event => selectReceiver(event.target.value)}>
            <option value="system">Auto-detect receiver</option>
            {receivers.map(option => <option key={option.id} value={option.id}>{option.name}</option>)}
          </select></label>
          {!testing && <button className="secondary" onClick={() => send("listMics")}>Refresh microphones</button>}
          {test.detectedChannels !== undefined && test.detectedChannels > 2 && <p>{test.detectedChannels} channels detected. This test checks the first two.</p>}
        </>}
        <div className="microphone-picker">
          <label>{receiver && test.state === "idle" ? "Receiver channel 1" : test.phone.name}
            <meter value={test.phone.level} min={0} max={1} aria-label={receiver ? "Receiver channel 1 level" : "Phone microphone level"} /></label>
          {receiver && <label>{hasRight ? "Left participant" : "Participant"}<input value={left} maxLength={48} onChange={event => setLeft(event.target.value)} /></label>}
          {hasRight && <label>{receiver && test.state === "idle" ? "Receiver channel 2" : test.headset.name}
            <meter value={test.headset.level} min={0} max={1} aria-label={receiver ? "Receiver channel 2 level" : "Headset microphone level"} /></label>}
          {receiver && hasRight && <label>Right participant<input value={right} maxLength={48} onChange={event => setRight(event.target.value)} /></label>}
        </div>
        {test.message && <p role="status">{test.message}</p>}
        {testing ? <button className="stop wide" onClick={() => send("stopMicTest")}><Square />Stop test</button> :
          <button className="primary wide" onClick={() => receiver ? send("startReceiverTest", receiverId) : send("startMicTest")}><Mic />Start 15-second test</button>}
        {test.canReplay && <>
          <button className="secondary wide" onClick={() => send("replayPhoneMic")}><Play />{receiver ? `Replay ${left.trim() || (hasRight ? "left channel" : "receiver")}` : "Replay phone mic"}</button>
          {(test.canReplaySecond ?? true) && <button className="secondary wide" onClick={() => send("replayHeadsetMic")}><Play />{receiver ? `Replay ${right.trim() || "right channel"}` : "Replay headset mic"}</button>}
        </>}
        <Dialog.Close asChild><button className="wide">Close</button></Dialog.Close>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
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
    <p>{search ? "Try a shorter phrase or check the transcription queue." : "Tap New visit to record your first conversation."}</p>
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

const upgradeLabels = { small: "Whisper Small", large: "Whisper Large v3 Turbo" };

function UpgradeVisit({ visit, data, send }: { visit: Visit; data: Unlocked; send: Send }) {
  const [choice, setModel] = useState<UpgradeModel>("small");
  const [chargingOnly, setChargingOnly] = useState(true);
  const models = data.upgradeModels;
  if (!models) return null;
  const job = data.upgrades?.jobs.find(job => job.visitId === visit.id);
  const model = visit.transcriptModel === "small" ? "large" : choice;
  const name = model === "small" ? "Small" : "Large";
  const canUpgrade = visit.transcriptModel !== "large";
  return <section className="panel upgrade">
    <h2>Transcript model</h2>
    <p>{visit.transcriptModel ? upgradeLabels[visit.transcriptModel] : "Whisper Tiny English"}</p>
    {!job && canUpgrade && <Dialog.Root>
      <Dialog.Trigger asChild><button className="secondary wide">Upgrade whole visit</button></Dialog.Trigger>
      <Dialog.Portal>
        <Dialog.Overlay className="overlay" />
        <Dialog.Content className="sheet">
          <Dialog.Title>Upgrade whole visit</Dialog.Title>
          <Dialog.Description>All saved speech is transcribed again on this phone. The current transcript stays available until the upgrade finishes.</Dialog.Description>
          <label>Model<select value={model} onChange={e => setModel(e.target.value === "large" ? "large" : "small")}>
            {visit.transcriptModel !== "small" && <option value="small">Whisper Small · 488 MB</option>}
            <option value="large">Whisper Large v3 Turbo · 574 MB</option>
          </select></label>
          <label className="check"><input type="checkbox" checked={chargingOnly} onChange={e => setChargingOnly(e.target.checked)} />Process only while plugged in</label>
          {models[model] === "downloading" ? <p role="status">Downloading and verifying the model…</p> : models[model] === "missing" ?
            <button className="secondary wide" onClick={() => send(`download${name}`)}><Download />Download {name}</button> :
            <Dialog.Close asChild><button className="primary wide" onClick={() => send(chargingOnly ? `charge${name}` : `upgrade${name}`, visit.id)}>Queue upgrade</button></Dialog.Close>}
          <Dialog.Close asChild><button className="wide">Close</button></Dialog.Close>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>}
    {job && <UpgradeQueue data={data} send={send} visitId={visit.id} />}
  </section>;
}

function UpgradeQueue({ data, send, visitId }: { data: Unlocked; send: Send; visitId?: number }) {
  const queue = data.upgrades;
  const entries = queue?.jobs.filter(job => visitId === undefined || job.visitId === visitId);
  if (!queue || !entries?.length) return null;
  return <section className={visitId === undefined ? "panel upgrade" : "upgrade"} aria-label="Transcript upgrades">
    {visitId === undefined && <h2>Transcript upgrades</h2>}
    <button className="primary wide upgrade-control" onClick={() => send(queue.paused ? "playUpgrades" : "pauseUpgrades")}>
      {queue.paused ? <><Play />Resume upgrades</> : <><Pause />Pause upgrades</>}
    </button>
    {entries.map(job => {
      const visit = data.visits.find(visit => visit.id === job.visitId);
      let status = "Queued";
      if (job.state === "failed") status = "Upgrade failed. The transcript is still available.";
      else if (queue.paused) status = job.state === "working" ? "Pausing after this clip" : "Paused";
      else if (job.chargingOnly && !queue.charging) status = "Waiting for power";
      else if (data.state !== "idle" && data.state !== "paused") status = "Waiting for the microphone to stop";
      else if (job.state === "working") status = job.etaMs === null ? "Estimating time…" : `About ${Math.max(1, Math.ceil(job.etaMs / 60_000))} min left`;
      else if (job.etaMs !== null) status = `Queued · about ${Math.max(1, Math.ceil(job.etaMs / 60_000))} min of processing left`;
      return <div key={job.visitId} className="upgrade-job">
        <b>{upgradeLabels[job.model]}</b>{visitId === undefined && visit && <small>{stamp(visit.startedAt)}</small>}
        <progress value={job.done} max={job.total} aria-label="Upgrade progress" />
        <small>{job.done} of {job.total} clips · {status}</small>
        <div className="row">
          {job.state === "failed" && <button onClick={() => send("retryUpgrade", job.visitId)}>Retry</button>}
          <button onClick={() => send("cancelUpgrade", job.visitId)}>Cancel upgrade</button>
        </div>
      </div>;
    })}
  </section>;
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
  const waitingForTransfer = !!visit.mixed && (!!backlog || !!data.upgrades?.jobs.some(job => job.visitId === visit.id));
  return (
    <section>
      <h1>Visit transcript</h1>
      <time>{stamp(visit.startedAt)} · {visit.interrupted ? "Interrupted" : visit.endedAt == null ? "In progress" : "Stopped " + clockSeconds(visit.endedAt)}</time>
      {visit.interrupted && <p className="notice">Recording was interrupted. The last audio may be missing.</p>}
      {finished && visit.segments.length > 0 && <button className="primary wide" disabled={data.state !== "idle"}
        onClick={() => data.playingVisitId === visit.id ? send("stopPlayback") : send("replayVisit", visit.id)}>
        {data.playingVisitId === visit.id ? <><Square />Stop visit playback</> : <><Play />Play whole visit</>}
      </button>}
      {canCopy && <div className="panel">
        <button className="primary wide" onClick={() => send(plain ? "copyPlain" : "copy", visit.id)}><Copy />Copy whole visit</button>
        <label className="check"><input type="checkbox" checked={plain} onChange={e => setPlain(e.target.checked)} />Plain text without timestamps</label>
        <button className="secondary wide" onClick={() => send("shareTranscript", visit.id)}>Share transcript</button>
      </div>}
      {data.phoneTransfer && finished && visit.segments.length > 0 &&
        <button className="secondary wide" disabled={waitingForTransfer || data.sendingVisit || data.state !== "idle"} onClick={() => send("sendDesktop", visit.id)}>
          <QrCode />{data.sendingVisit ? "Sending visit…" : "Send to desktop"}
        </button>}
      {waitingForTransfer && data.phoneTransfer && <p>Send this visit when its transcript upgrade or initial transcription is complete.</p>}
      {backlog && <p className="notice">{backlog}. Copy is available after transcription finishes.</p>}
      {finished && !backlog && visit.segments.length > 0 && <UpgradeVisit visit={visit} data={data} send={send} />}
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
      {!visit && <UpgradeQueue data={data} send={send} />}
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
          <details className="panel">
            <summary>Settings</summary>
            {idle && !search && <DualMicTest data={data} send={send} />}
            <Retention days={data.retentionDays} send={send} />
          </details>
        </>}
    </>
  );
}
