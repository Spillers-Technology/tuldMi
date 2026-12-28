// @vitest-environment jsdom
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "../../app/App";
import { compareEvents } from "../../lib/ipc/backend";
import { DEFAULT_SETTINGS, MUSIC_NOTE } from "../../lib/ipc/types";
import type { SpeechEvent } from "../../lib/ipc/types";
import { MINUTE, stamp, startOfDay } from "../../lib/time";
import { localMinuteChoices } from "./localTime";

vi.mock("../../components/viz/RecordingIndicator", () => ({ RecordingIndicator: () => null }));
vi.mock("../../components/viz/LiveMeter", () => ({ LiveMeter: () => null }));

const now = new Date(2026, 11, 5, 12).getTime();
const settings = {
  ...DEFAULT_SETTINGS,
  onboardingComplete: true,
  remoteTranscription: { authentication: "authentik", endpoint: "https://fixture.invalid", model: "base.en", issuer: "https://fixture.invalid", clientId: "fixture" },
};
const idFor = (index: number) => `00000000-0000-4000-8000-${String(index).padStart(12, "0")}`;
function recording(index: number, startedAt: number): SpeechEvent {
  const id = idFor(index);
  const source = index % 2 === 0 ? "system" : "mic";
  return {
    id, startedAt, endedAt: startedAt + 1_000, source, sessionId: idFor(0),
    speaker: null, status: "done", audio: null, audioExpired: false, language: null, modelId: null, error: null,
    segments: [{
      id: `segment-${index}`, eventId: id, startMs: 0, endMs: 1_000, confidence: null,
      speaker: source === "system" ? { id: idFor(900), label: "Dana", kind: "person" } : null,
      text: `Synthetic line ${index}.`,
    }],
  };
}

type CursorArgs = { id?: string; before?: number; beforeId?: string; limit?: number; query?: string };
function clipboardFixture() {
  const writeText = vi.fn(async (_: string) => {});
  const write = vi.fn();
  return { write, writeText };
}
let clipboard: ReturnType<typeof clipboardFixture>;
function nativeFixture(events: SpeechEvent[], opts: {
  failHistory?: boolean;
  failFirstPageOnce?: boolean;
  jump?: { target: SpeechEvent; gate: Promise<void> };
  historyGate?: Promise<void>;
  pauseBefore?: number;
} = {}) {
  let shared = events.map((ev) => ({
    id: ev.id, started: ev.startedAt, device: "Fixture laptop", source: ev.source, transcript: ev.segments[0].text,
  }));
  let failFirstPage = opts.failFirstPageOnce;
  const commands = vi.fn((cmd, raw) => {
    const args = raw as CursorArgs;
    if (cmd === "get_settings") return settings;
    if (cmd === "get_status") return opts.jump ? {
      state: "recording", transcriber: "working", sources: [], backlog: 1,
      queue: { oldestEventId: opts.jump.target.id, audioMs: 1000 },
    } : null;
    if (cmd === "get_event") {
      const target = events.find((event) => event.id === args.id) ?? null;
      return opts.jump ? opts.jump.gate.then(() => target) : target;
    }
    if (cmd === "search" && opts.jump) {
      const ev = opts.jump.target;
      return [{ eventId: ev.id, segmentId: ev.segments[0].id, source: ev.source, at: ev.startedAt, snippet: ev.segments[0].text }];
    }
    if (cmd === "list_models") return [];
    if (cmd === "library_delete") {
      shared = shared.filter((clip) => clip.id !== args.id);
      return null;
    }
    if (cmd === "delete_event") {
      events = events.filter((ev) => ev.id !== args.id);
      return null;
    }
    if (cmd === "list_events" || cmd === "library_clips") {
      if (cmd === "list_events" && failFirstPage) {
        failFirstPage = false;
        throw new Error("First page unavailable");
      }
      if (args.beforeId === "") throw new Error("Invalid UUID");
      if (opts.failHistory && args.beforeId) throw new Error("History unavailable");
      const matches = (ev: { startedAt: number; id: string }) =>
        args.before === undefined || compareEvents(ev, { startedAt: args.before, id: args.beforeId ?? "" }) < 0;
      const page = () => {
        if (cmd === "list_events") return events.filter(matches).sort((a, b) => compareEvents(b, a)).slice(0, args.limit);
        const clips = shared.filter((clip) => matches({ startedAt: clip.started, id: clip.id }) &&
          (!args.query || clip.transcript.toLowerCase().includes(args.query.toLowerCase()))).reverse();
        return { clips: clips.slice(0, 50), more: clips.length > 50 };
      };
      const paused = args.before !== undefined && (opts.pauseBefore === undefined || args.before === opts.pauseBefore);
      return paused && opts.historyGate ? opts.historyGate.then(page) : page();
    }
    throw new Error(`Unexpected command: ${cmd}`);
  });
  mockIPC(commands, { shouldMockEvents: true });
  return commands;
}

beforeEach(() => {
  vi.spyOn(Date, "now").mockReturnValue(now);
  vi.spyOn(navigator, "platform", "get").mockReturnValue("MacIntel");
  vi.stubGlobal("IntersectionObserver", class { observe() {} disconnect() {} });
  vi.stubGlobal("matchMedia", (query: string) => ({ matches: query.includes("reduced-motion"), addEventListener() {}, removeEventListener() {} }));
  vi.stubGlobal("CSS", { escape: (text: string) => text });
  // jsdom has no layout. Give the real virtualizer a viewport and measured rows.
  vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockImplementation(function (this: HTMLElement) {
    return this.hasAttribute("data-index") ? 60 : 600;
  });
  vi.spyOn(HTMLElement.prototype, "offsetWidth", "get").mockReturnValue(800);
  vi.spyOn(Element.prototype, "clientHeight", "get").mockReturnValue(600);
  vi.spyOn(Element.prototype, "scrollHeight", "get").mockImplementation(function (this: Element) {
    return parseFloat(this.querySelector<HTMLElement>("[data-virtual-size]")?.style.height ?? "") || 600;
  });
  HTMLElement.prototype.scrollTo = function (opts) {
    if (typeof opts !== "object" || opts.top == null || opts.top === this.scrollTop) return;
    this.scrollTop = opts.top;
    queueMicrotask(() => this.dispatchEvent(new Event("scroll")));
  };
  HTMLElement.prototype.scrollIntoView = () => {};
  vi.spyOn(window, "scrollTo").mockImplementation(() => {});
  vi.spyOn(HTMLMediaElement.prototype, "pause").mockImplementation(() => {});
  vi.spyOn(HTMLMediaElement.prototype, "load").mockImplementation(() => {});
  clipboard = clipboardFixture();
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: clipboard });
  window.location.hash = "#/timeline";
});
afterEach(async () => {
  cleanup();
  await Promise.resolve();
  clearMocks();
  Reflect.deleteProperty(navigator, "clipboard");
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function commitPreparedCopy() {
  const copy = await screen.findByText("Copy prepared transcript", { selector: "button" }, { timeout: 5_000 });
  fireEvent.click(copy);
}

function pausedPage() {
  let resume!: () => void;
  const historyGate = new Promise<void>((resolve) => { resume = resolve; });
  return { historyGate, resume };
}

describe("transcript copy from the desktop routes", () => {
  const conversation = Array.from({ length: 210 }, (_, i) => recording(i + 1, now - 28 * MINUTE + Math.floor(i / 3) * 24_000));

  it("waits for explicit Retry after a deep link's initial page fails", async () => {
    const target = conversation[0];
    window.location.hash = `#/timeline/${target.id}`;
    const invoke = nativeFixture([target], { failFirstPageOnce: true });
    render(<App />);
    const retry = await screen.findByText("Retry", { selector: "button" });
    expect(invoke.mock.calls.filter(([cmd]) => cmd === "list_events")).toHaveLength(1);
    fireEvent.click(retry);
    await waitFor(() => {
      expect(document.activeElement?.closest("[data-event-id]")?.getAttribute("data-event-id")).toBe(target.id);
    });
    expect(invoke.mock.calls.filter(([cmd]) => cmd === "list_events")).toHaveLength(2);
  });

  it.each(["command palette", "queue notice"])("reloads an interrupted same-URL jump from the %s", { timeout: 15_000 }, async (source) => {
    const target = conversation[0];
    const gate = pausedPage();
    window.location.hash = `#/timeline/${target.id}`;
    const invoke = nativeFixture(conversation, { jump: { target, gate: gate.historyGate } });
    render(<App />);
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("get_event", { id: target.id }), { timeout: 5_000 });
    fireEvent.wheel(screen.getByRole("feed"));
    await act(async () => gate.resume());
    expect(screen.queryByText("Synthetic line 1.")).toBeNull();

    if (source === "command palette") {
      fireEvent.keyDown(document.body, { key: "k", metaKey: true });
      fireEvent.change(await screen.findByLabelText("Search transcripts"), { target: { value: "Synthetic" } });
      // The palette debounces its query before rendering the async result.
      fireEvent.click(await screen.findByRole("option", {}, { timeout: 5_000 }));
    } else {
      fireEvent.click(screen.getByText("Review oldest"));
    }
    await waitFor(() => {
      expect(document.querySelector(`[data-event-id="${target.id}"] [aria-expanded="true"]`)).toBeTruthy();
    }, { timeout: 5_000 });
    expect(invoke.mock.calls.filter(([cmd]) => cmd === "get_event")).toHaveLength(2);
  });

  it("reveals and focuses a deep link inside a folded music run with bounded rendering", async () => {
    const target = idFor(35);
    window.location.hash = `#/timeline/${target}`;
    nativeFixture(conversation.map((ev) => ({ ...ev, status: "empty", error: MUSIC_NOTE })));
    render(<App />);
    await waitFor(() => {
      expect(document.activeElement?.closest("[data-event-id]")?.getAttribute("data-event-id")).toBe(target);
    }, { timeout: 5_000 });
    expect(document.querySelectorAll("[data-event-id]").length).toBeLessThan(30);
    fireEvent.keyDown(document.body, { key: "j" });
    await waitFor(() => {
      expect(document.activeElement?.closest("[data-event-id]")?.getAttribute("data-event-id")).toBe(idFor(36));
    });
    fireEvent.keyDown(document.body, { key: "End" });
    await waitFor(() => expect(document.querySelector(`[data-event-id="${idFor(210)}"]`)).toBeTruthy());
    expect(document.querySelector(`[data-event-id="${target}"]`)).toBeNull();
  });

  it("leaves focus alone if the user scrolls before a revealed row mounts", async () => {
    nativeFixture(conversation.slice(0, 100));
    render(<App />);
    await screen.findByText("Synthetic line 100.", {}, { timeout: 5_000 });
    const feed = screen.getByRole("feed");
    expect(screen.queryByText("Synthetic line 10.")).toBeNull();
    // Inject wheel input between the jump's scroll command and the scroll event
    // that commits the new virtual window.
    const scroll = feed.scrollTo.bind(feed);
    let interrupted = false;
    feed.scrollTo = (opts) => {
      if (typeof opts !== "object") return;
      if (!interrupted && (opts.top ?? Infinity) < 1000) {
        interrupted = true;
        feed.dispatchEvent(new Event("wheel", { bubbles: true }));
      }
      scroll(opts);
    };
    window.location.hash = `#/timeline/${idFor(10)}`;
    const line = await screen.findByText("Synthetic line 10.", {}, { timeout: 5_000 });
    expect(interrupted).toBe(true);
    expect(line.closest("[data-event-id]")?.contains(document.activeElement)).toBe(false);
  });

  it("copies from a mounted conversation header", async () => {
    nativeFixture(conversation.slice(0, 3));
    render(<App />);
    fireEvent.click(await screen.findByText("Copy conversation", { selector: "button" }));
    expect(clipboard.writeText.mock.calls[0][0].split("\n")).toHaveLength(3);
  });

  it("copies a whole conversation beyond the visible page, preserving equal timestamp rows", { timeout: 15_000 }, async () => {
    const nextDay = new Date(startOfDay(now));
    nextDay.setDate(nextDay.getDate() + 1);
    const invoke = nativeFixture([recording(998, now - 40 * MINUTE), ...conversation, recording(999, nextDay.getTime())]);
    render(<App />);
    const row = await screen.findByText("Synthetic line 210.");
    expect(screen.queryByText("Synthetic line 1.")).toBeNull();
    expect(document.querySelectorAll("[data-event-id]").length).toBeLessThan(30);
    // The conversation header itself is outside the mounted window.
    fireEvent.click(row);
    fireEvent.click(screen.getByText("Copy selected conversation", { selector: "button" }));
    expect(clipboard.write).not.toHaveBeenCalled();
    expect(clipboard.writeText).not.toHaveBeenCalled();
    await commitPreparedCopy();
    await waitFor(() => expect(clipboard.writeText).toHaveBeenCalledTimes(1), { timeout: 5_000 });
    const copied = clipboard.writeText.mock.calls[0][0].split("\n");
    expect(copied).toHaveLength(210);
    expect(copied[0]).toBe(`[${stamp(conversation[0].startedAt)}] Me: Synthetic line 1.`);
    expect(copied.at(-1)).toContain("Dana: Synthetic line 210.");
    expect(invoke).toHaveBeenCalledWith("list_events", { before: nextDay.getTime(), beforeId: undefined, limit: 200 });
    expect(invoke.mock.calls.some(([cmd, args]) => cmd === "list_events" && args.beforeId === idFor(11))).toBe(true);
  });

  it("copies a recent window and a custom historical interval without scrolling", { timeout: 15_000 }, async () => {
    nativeFixture([recording(998, now - 90 * MINUTE), recording(999, now - 30 * MINUTE), ...conversation, recording(1000, now)]);
    render(<App />);
    fireEvent.click(await screen.findByText("Copy last 30 min", { selector: "button" }));
    await commitPreparedCopy();
    await waitFor(() => expect(clipboard.writeText).toHaveBeenCalledTimes(1), { timeout: 5_000 });
    const copied = clipboard.writeText.mock.calls[0][0].split("\n");
    expect(copied).toHaveLength(211);
    expect(copied[0]).toContain("Synthetic line 999.");
    expect(copied.at(-1)).toContain("Synthetic line 210.");

    const trigger = screen.getByText("Copy time range…", { selector: "button" });
    fireEvent.click(trigger);
    const dialog = screen.getByRole("dialog", { name: "Copy a time range" });
    fireEvent.change(within(dialog).getByLabelText("Start"), { target: { value: "2026-12-05T10:29" } });
    fireEvent.change(within(dialog).getByLabelText("End"), { target: { value: "2026-12-05T10:28" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Copy transcript" }));
    expect(within(dialog).getByRole("alert").textContent).toContain("after the start time");
    expect(clipboard.writeText).toHaveBeenCalledTimes(1);
    fireEvent.change(within(dialog).getByLabelText("End"), { target: { value: "2026-12-05T10:31" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Copy transcript" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    await commitPreparedCopy();
    await waitFor(() => expect(clipboard.writeText).toHaveBeenCalledTimes(2), { timeout: 5_000 });
    expect(clipboard.writeText.mock.calls[1][0]).toContain("Synthetic line 998.");
    await waitFor(() => expect(document.activeElement).toBe(trigger));
  });

  it("copies a complete loaded conversation in one click", async () => {
    nativeFixture([recording(1, now - 20 * MINUTE), recording(2, now - 10 * MINUTE)]);
    render(<App />);
    fireEvent.click(await screen.findByText("Synthetic line 1."));
    fireEvent.click(screen.getByText("Copy selected conversation", { selector: "button" }));
    expect(clipboard.writeText).toHaveBeenCalledTimes(1);
    expect(clipboard.write).not.toHaveBeenCalled();
    expect(clipboard.writeText.mock.calls[0][0]).toContain("Synthetic line 1.");
    expect(clipboard.writeText.mock.calls[0][0]).not.toContain("Synthetic line 2.");
  });

  it("extends the row selection with Shift+K and leaves snippet and input copying alone", async () => {
    nativeFixture(conversation.slice(0, 3));
    render(<App />);
    const last = await screen.findByText("Synthetic line 3.");
    fireEvent.click(last);
    fireEvent.keyDown(document.body, { key: "K", shiftKey: true });
    await screen.findByText("2 events selected");

    const selection = window.getSelection()!;
    selection.selectAllChildren(last);
    expect(fireEvent.keyDown(document.body, { key: "c", metaKey: true })).toBe(true);
    fireEvent.click(last, { shiftKey: true });
    expect(selection.toString()).toBe("Synthetic line 3.");
    expect(clipboard.writeText).not.toHaveBeenCalled();
    selection.removeAllRanges();
    expect(fireEvent.keyDown(document.body, { key: "c", metaKey: true })).toBe(false);
    await waitFor(() => expect(clipboard.writeText.mock.calls[0][0]).toContain("Synthetic line 2."));
    expect(clipboard.writeText.mock.calls[0][0]).toContain("Synthetic line 3.");
    expect(clipboard.writeText.mock.calls[0][0]).not.toContain("Synthetic line 1.");

    fireEvent.click(screen.getByText("Copy time range…", { selector: "button" }));
    expect(fireEvent.keyDown(screen.getByLabelText("Start"), { key: "c", metaKey: true })).toBe(true);
    expect(clipboard.writeText).toHaveBeenCalledTimes(1);
  });

  it("reads all matching server pages and includes device and audio source", async () => {
    window.location.hash = "#/library";
    const invoke = nativeFixture(conversation.slice(0, 120));
    render(<App />);
    await screen.findByText("Synthetic line 120.");
    expect(screen.queryByText("Synthetic line 1.")).toBeNull();
    fireEvent.click(screen.getByText("Copy last 30 min", { selector: "button" }));
    await commitPreparedCopy();
    await waitFor(() => expect(clipboard.writeText).toHaveBeenCalledTimes(1), { timeout: 5_000 });
    const copied = clipboard.writeText.mock.calls[0][0].split("\n");
    expect(copied).toHaveLength(120);
    expect(copied[0]).toContain("Fixture laptop · Microphone: Synthetic line 1.");
    expect(copied.at(-1)).toContain("Fixture laptop · System audio: Synthetic line 120.");
    expect(invoke).toHaveBeenCalledWith("library_clips", { query: "", before: now, beforeId: "00000000-0000-0000-0000-000000000000" });
  });

  it("preserves the clipboard when a later history page fails", { timeout: 15_000 }, async () => {
    nativeFixture(conversation, { failHistory: true });
    render(<App />);
    fireEvent.click(await screen.findByText("Copy latest conversation", { selector: "button" }));
    await screen.findByText("Couldn't read the transcript history. Try copying again.");
    expect(clipboard.writeText).not.toHaveBeenCalled();
  });

  it("retires prepared text when a local event is deleted", async () => {
    const invoke = nativeFixture(conversation);
    render(<App />);
    const line = await screen.findByText("Synthetic line 210.");
    fireEvent.click(screen.getByText("Copy last 30 min", { selector: "button" }));
    await screen.findByText("Copy prepared transcript", { selector: "button" });
    fireEvent.click(line);
    fireEvent.click(await screen.findByText("Delete", { selector: "button" }));
    fireEvent.click(await screen.findByRole("button", { name: "Delete event" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("delete_event", { id: idFor(210) }));
    await waitFor(() => expect(screen.queryByText("Synthetic line 210.")).toBeNull());
    expect(screen.queryByText("Copy prepared transcript")).toBeNull();
    expect(clipboard.writeText).not.toHaveBeenCalled();
  });

  it.each(["prepared", "pending"])("retires a %s copy after a shared recording is deleted", async (state) => {
    window.location.hash = "#/library";
    const gate = pausedPage();
    const invoke = nativeFixture(conversation.slice(0, 2), state === "pending" ? gate : {});
    render(<App />);
    const line = await screen.findByText("Synthetic line 2.");
    fireEvent.click(screen.getByText("Copy last 30 min", { selector: "button" }));
    await screen.findByText(state === "pending" ? "Preparing transcript…" : "Copy prepared transcript");
    fireEvent.click(within(line.closest("article")!).getByRole("button", { name: "Delete shared copy" }));
    const dialog = await screen.findByRole("dialog", { name: "Delete shared recording?" });
    fireEvent.click(within(dialog).getByRole("button", { name: "Delete shared copy" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("library_delete", { id: idFor(2) }));
    await waitFor(() => expect(screen.queryByText("Synthetic line 2.")).toBeNull());
    await act(async () => gate.resume());
    expect(screen.queryByText("Copy prepared transcript")).toBeNull();
    expect(clipboard.writeText).not.toHaveBeenCalled();
    fireEvent.click(screen.getByText("Copy last 30 min", { selector: "button" }));
    await commitPreparedCopy();
    expect(clipboard.writeText.mock.calls[0][0]).toContain("Synthetic line 1.");
    expect(clipboard.writeText.mock.calls[0][0]).not.toContain("Synthetic line 2.");
  });

  it.each(["Cancel", "Escape", "Close"])("retires a custom range read when dismissed via %s", async (method) => {
    window.location.hash = "#/library";
    const gate = pausedPage();
    nativeFixture([recording(1, now - 15 * MINUTE)], gate);
    render(<App />);
    await screen.findByText("Synthetic line 1.");
    const trigger = screen.getByText("Copy time range…", { selector: "button" });
    fireEvent.click(trigger);
    const dialog = screen.getByRole("dialog", { name: "Copy a time range" });
    fireEvent.click(within(dialog).getByRole("button", { name: "Copy transcript" }));
    await within(dialog).findByText("Preparing…");
    if (method === "Escape") fireEvent.keyDown(within(dialog).getByLabelText("Start"), { key: "Escape" });
    else fireEvent.click(within(dialog).getByRole("button", { name: method }));
    await waitFor(() => expect(document.activeElement).toBe(trigger));
    await act(async () => gate.resume());
    expect(screen.queryByText("Transcript ready to copy.")).toBeNull();
    expect(clipboard.write).not.toHaveBeenCalled();
    expect(clipboard.writeText).not.toHaveBeenCalled();
  });

  it.each(["copy", "cut", "blur", "tuldmi:clipboard-intent"])("retires a late history reply after a newer %s", async (kind) => {
    window.location.hash = "#/library";
    const gate = pausedPage();
    const invoke = nativeFixture([recording(1, now - 15 * MINUTE)], gate);
    render(<App />);
    const text = await screen.findByText("Synthetic line 1.");
    fireEvent.click(screen.getByText("Copy last 30 min", { selector: "button" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("library_clips",
      { query: "", before: now, beforeId: "00000000-0000-0000-0000-000000000000" }));
    fireEvent(kind === "copy" || kind === "cut" ? text : window, new Event(kind, { bubbles: true }));
    await act(async () => gate.resume());
    expect(screen.queryByText("Transcript ready to copy.")).toBeNull();
    expect(clipboard.write).not.toHaveBeenCalled();
    expect(clipboard.writeText).not.toHaveBeenCalled();
  });

  it("lets an open custom range retry before the canceled IPC returns", async () => {
    window.location.hash = "#/library";
    const gate = pausedPage();
    const invoke = nativeFixture([recording(1, now - 15 * MINUTE), recording(2, now - MINUTE)], { ...gate, pauseBefore: now });
    render(<App />);
    await screen.findByText("Synthetic line 1.");
    fireEvent.click(screen.getByText("Copy time range…", { selector: "button" }));
    const dialog = screen.getByRole("dialog", { name: "Copy a time range" });
    fireEvent.click(within(dialog).getByRole("button", { name: "Copy transcript" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("library_clips",
      { query: "", before: now, beforeId: "00000000-0000-0000-0000-000000000000" }));

    await act(async () => { fireEvent(window, new Event("blur")); });
    fireEvent.change(within(dialog).getByLabelText("End"), { target: { value: "2026-12-05T11:55" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Copy transcript" }));
    const prepared = await screen.findByText("Copy prepared transcript", { selector: "button" });
    await act(async () => gate.resume());
    fireEvent.click(prepared);
    expect(clipboard.writeText).toHaveBeenCalledTimes(1);
    expect(clipboard.writeText.mock.calls[0][0]).toContain("Synthetic line 1.");
    expect(clipboard.writeText.mock.calls[0][0]).not.toContain("Synthetic line 2.");
  });

  it("disables copy during the filter debounce and only copies the newly applied shared search", async () => {
    window.location.hash = "#/library";
    const gate = pausedPage();
    const invoke = nativeFixture([recording(1, now - 15 * MINUTE), recording(2, now - 10 * MINUTE)], gate);
    render(<App />);
    await screen.findByText("Synthetic line 1.");
    const copy = screen.getByText("Copy last 30 min", { selector: "button" }) as HTMLButtonElement;
    fireEvent.click(copy);
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("library_clips",
      { query: "", before: now, beforeId: "00000000-0000-0000-0000-000000000000" }));
    fireEvent.change(screen.getByLabelText("Search shared transcripts"), { target: { value: "Line 2." } });
    expect(copy.disabled).toBe(true);
    await act(async () => gate.resume());
    expect(screen.queryByText("Transcript ready to copy.")).toBeNull();
    // The list remounts for a new query. Both rows disappear while that page loads.
    const filteredCopy = await waitFor(() => {
      expect(screen.queryByText("Synthetic line 1.")).toBeNull();
      expect(screen.getByText("Synthetic line 2.")).toBeTruthy();
      const button = screen.getByText("Copy last 30 min", { selector: "button" }) as HTMLButtonElement;
      expect(button.disabled).toBe(false);
      return button;
    });
    fireEvent.click(filteredCopy);
    await commitPreparedCopy();
    const result = clipboard.writeText.mock.calls[0][0];
    expect(result).toContain("Synthetic line 2.");
    expect(result).not.toContain("Synthetic line 1.");
  });

  const fallback = localMinuteChoices("2026-11-01T01:15");
  it.skipIf(fallback.length !== 2)("keeps the second default occurrence through a fall-back and requires an edited choice", async () => {
    const end = fallback[1];
    const start = end - 30 * MINUTE;
    vi.spyOn(Date, "now").mockReturnValue(end);
    nativeFixture([recording(1, start), recording(2, end - MINUTE), recording(3, end)]);
    render(<App />);
    const trigger = await screen.findByText("Copy time range…", { selector: "button" });
    fireEvent.click(trigger);
    expect((screen.getByLabelText("Start offset") as HTMLSelectElement).value).toBe(String(start));
    expect((screen.getByLabelText("End offset") as HTMLSelectElement).value).toBe(String(end));

    const startInput = screen.getByLabelText("Start");
    fireEvent.change(startInput, { target: { value: "2026-11-01T01:44" } });
    const offset = screen.getByLabelText("Start offset") as HTMLSelectElement;
    expect(offset.value).toBe("");
    expect(offset.validity.valueMissing).toBe(true);
    fireEvent.change(startInput, { target: { value: "2026-11-01T01:45" } });
    fireEvent.change(offset, { target: { value: String(start) } });
    fireEvent.click(screen.getByText("Copy transcript", { selector: "button" }));
    expect(clipboard.writeText.mock.calls[0][0]).toContain("Synthetic line 1.");
    expect(clipboard.writeText.mock.calls[0][0]).toContain("Synthetic line 2.");
    expect(clipboard.writeText.mock.calls[0][0]).not.toContain("Synthetic line 3.");
  });
});
