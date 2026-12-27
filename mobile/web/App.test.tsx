import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { App } from "./App";
import type { Unlocked } from "./bridge";

const action = vi.fn();

function session(): Unlocked {
  return {
    locked: false, model: "ready", message: null, mic: true, notifications: true,
    state: "idle", elapsedMs: 0, error: null, retentionDays: 7, playingId: null,
    visits: [{
      id: 12, startedAt: 1_800_000_000_000, endedAt: 1_800_000_060_000, interrupted: false,
      segments: [
        { id: 1, offsetMs: 0, durationMs: 1200, status: "done", text: "Synthetic beginning" },
        { id: 2, offsetMs: 2000, durationMs: 2300, status: "done", text: "Second phrase" },
      ],
    }],
  };
}
let data: Unlocked;
const refresh = () => fireEvent(document, new Event("visibilitychange"));
const click = (name: string) => fireEvent.click(screen.getByRole("button", { name }));

beforeEach(() => {
  data = session();
  window.TuldMi = { action, snapshot: () => JSON.stringify(data) };
  vi.spyOn(window, "scrollTo").mockImplementation(() => {});
  vi.spyOn(document, "hidden", "get").mockReturnValue(false);
});

afterEach(() => {
  cleanup();
  action.mockReset();
  vi.restoreAllMocks();
  delete window.TuldMi;
});

it("introduces the alpha and guides a new user to their first recording", () => {
  data.visits = [];
  const snapshot = window.TuldMi!.snapshot;
  window.TuldMi!.snapshot = () => JSON.stringify({ locked: true, message: null });
  render(<App />);
  expect(screen.getByText("Alpha")).toBeTruthy();
  expect(screen.getByRole("heading", { name: /Your conversations, remembered/i })).toBeTruthy();
  window.TuldMi!.snapshot = snapshot;
  click("Unlock visits");
  expect(screen.getByText(/Tap New visit/)).toBeTruthy();
  click("New visit");
  click("Cancel");
  expect(action).toHaveBeenCalledTimes(1);
  expect(action).toHaveBeenCalledWith("unlock", "");
});

it("requires explicit consent, requests permissions from Start and stays idle on denial", () => {
  data.mic = data.notifications = false;
  data.model = "missing";
  render(<App />);
  click("New visit");
  expect(screen.getByRole("dialog", { name: "Start recording?" }).textContent).toContain("everyone agrees to be recorded");
  expect(screen.getByText(/Allow microphone access and notifications/)).toBeTruthy();
  expect(action).not.toHaveBeenCalled();
  data.error = "Permission denied";
  click("Confirm and start");
  expect(action).toHaveBeenCalledWith("start", "");
  expect(screen.getByRole("alert").textContent).toContain("Permission denied");
  expect(screen.queryByText("Recording")).toBeNull();
  click("Download model");
  expect(action).toHaveBeenCalledWith("download", "");
});

it("shows recording, paused and stopping only when confirmed by the service", () => {
  data.state = "recording";
  data.elapsedMs = 125000;
  render(<App />);
  expect(screen.getByText("2:05")).toBeTruthy();
  click("Pause");
  expect(action).toHaveBeenCalledWith("pause", "");
  expect(screen.getByText("Recording")).toBeTruthy();
  data.state = "paused";
  refresh();
  click("Resume");
  expect(action).toHaveBeenCalledWith("resume", "");
  click("Stop visit");
  expect(action).toHaveBeenCalledWith("stop", "");
  data.state = "stopping";
  refresh();
  expect(screen.getByText("Stopping…")).toBeTruthy();
  expect(screen.queryByText("New visit")).toBeNull();
});

it("defaults to automatic recovery and lets the user start in manual mode", () => {
  render(<App />);
  click("New visit");
  const optOut = screen.getByRole<HTMLInputElement>("checkbox", { name: /Resume automatically/ });
  expect(optOut.checked).toBe(true);
  fireEvent.click(optOut);
  click("Confirm and start");
  expect(action).toHaveBeenLastCalledWith("startManual", "");
});

it("searches locally, keeps the whole visit in scope for copy and clears on hide", () => {
  render(<App />);
  fireEvent.change(screen.getByRole("searchbox"), { target: { value: "PHRASE" } });
  fireEvent.click(screen.getByText("phrase"));
  expect(screen.getByText("Synthetic beginning")).toBeTruthy();
  expect(action).not.toHaveBeenCalled();
  click("Copy whole visit");
  expect(action).toHaveBeenLastCalledWith("copy", "12");
  fireEvent.click(screen.getByRole("checkbox"));
  click("Copy whole visit");
  expect(action).toHaveBeenLastCalledWith("copyPlain", "12");
  click("Play 0:02");
  expect(action).toHaveBeenLastCalledWith("replay", "2");
  vi.spyOn(document, "hidden", "get").mockReturnValue(true);
  refresh();
  expect(screen.queryByText("Synthetic beginning")).toBeNull();
  expect(screen.queryByText("Copy whole visit")).toBeNull();
  vi.spyOn(document, "hidden", "get").mockReturnValue(false);
  refresh();
  expect((screen.getByRole("searchbox") as HTMLInputElement).value).toBe("");
  expect(screen.queryByText("Copy whole visit")).toBeNull();
});

it("warns about interrupted and pending visits, prevents partial copy and confirms deletion", () => {
  data.visits[0].interrupted = true;
  data.visits[0].segments[1].status = "failed";
  data.visits[0].segments[1].text = null;
  render(<App />);
  fireEvent.click(screen.getByText("Synthetic beginning"));
  expect(screen.getByText(/Recording was interrupted/)).toBeTruthy();
  expect(screen.queryByText("Copy whole visit")).toBeNull();
  click("Retry failed transcripts");
  expect(action).toHaveBeenLastCalledWith("retry", "");
  click("Delete visit");
  expect(within(screen.getByRole("dialog")).getByText(/Unfinished transcription/)).toBeTruthy();
  click("Cancel");
  expect(action).not.toHaveBeenCalledWith("delete", "12");
  click("Delete visit");
  click("Delete permanently");
  expect(action).toHaveBeenLastCalledWith("delete", "12");
});

it("requires confirmation before applying retention changes", () => {
  render(<App />);
  fireEvent.click(screen.getByText("Settings"));
  click("Keep visits for 7 days");
  fireEvent.change(screen.getByRole("combobox"), { target: { value: "1" } });
  expect(screen.getByText(/permanently delete older/)).toBeTruthy();
  expect(action).not.toHaveBeenCalled();
  click("Save retention");
  expect(action).toHaveBeenCalledWith("retention", "1");
});

it("drops history, search and controls if native authentication expires or the bridge fails", () => {
  render(<App />);
  expect(screen.getByText("Synthetic beginning")).toBeTruthy();
  window.TuldMi!.snapshot = () => JSON.stringify({ ...data, locked: true });
  refresh();
  expect(screen.queryByText("Synthetic beginning")).toBeNull();
  expect(screen.queryByRole("searchbox")).toBeNull();
  click("Unlock visits");
  expect(action).toHaveBeenCalledWith("unlock", "");
  delete window.TuldMi;
  refresh();
  expect(screen.getByText(/Visit controls unavailable/)).toBeTruthy();
  expect(screen.queryByText("New visit")).toBeNull();
});

it("acknowledges a covered screen only after removing the transcript", () => {
  const ready = vi.fn(() => {
    expect(screen.queryByText("Synthetic beginning")).toBeNull();
    expect(screen.getByText("Unlock visits")).toBeTruthy();
  });
  window.TuldMi!.lockedScreenReady = ready;
  render(<App />);
  expect(screen.getByText("Synthetic beginning")).toBeTruthy();
  ready.mockClear();
  window.TuldMi!.snapshot = () => JSON.stringify({ locked: true, message: null });
  refresh();
  expect(ready).toHaveBeenCalledOnce();
});

it("queues the whole visit on power and keeps its existing transcript available", () => {
  data.upgradeModels = { small: "missing", large: "ready" };
  data.upgrades = { paused: false, charging: false, jobs: [] };
  render(<App />);
  fireEvent.click(screen.getByText("Synthetic beginning"));
  click("Upgrade whole visit");
  fireEvent.change(screen.getByRole("combobox"), { target: { value: "large" } });
  click("Queue upgrade");
  expect(action).toHaveBeenLastCalledWith("chargeLarge", "12");
  data.upgrades.jobs = [{ visitId: 12, model: "large", chargingOnly: true, total: 2, done: 0, etaMs: null, state: "waiting" }];
  refresh();
  expect(screen.getByText(/Waiting for power/)).toBeTruthy();
  expect(screen.getByText("Second phrase")).toBeTruthy();
  data.upgrades.charging = true;
  Object.assign(data.upgrades.jobs[0], { done: 1, etaMs: 75_000, state: "working" });
  refresh();
  expect(screen.getByText(/About 2 min left/)).toBeTruthy();
  click("Pause upgrades");
  expect(action).toHaveBeenLastCalledWith("pauseUpgrades", "");
  data.upgrades.paused = true;
  refresh();
  expect(screen.getByText(/Pausing after this clip/)).toBeTruthy();
  click("Resume upgrades");
  expect(action).toHaveBeenLastCalledWith("playUpgrades", "");
});

it("shows the actual mic and lets a paused visit choose another input", () => {
  data.state = "recording";
  data.microphones = { selected: "phone", active: "Phone microphone", options: [
    { id: "phone", name: "Phone microphone" }, { id: "headset", name: "Headset microphone" },
  ] };
  render(<App />);
  expect(screen.getByText("Phone microphone")).toBeTruthy();
  click("Pause");
  data.state = "paused";
  data.microphones.active = null;
  refresh();
  fireEvent.change(screen.getByRole("combobox", { name: "Microphone" }), { target: { value: "headset" } });
  expect(action).toHaveBeenLastCalledWith("selectMic", "headset");
  data.microphones.selected = "headset";
  refresh();
  click("Resume");
  expect(action).toHaveBeenLastCalledWith("resume", "");
});

it("starts a separate dual mic test explicitly and clears its samples when closed", () => {
  data.micTest = { state: "idle", message: null, canReplay: false,
    phone: { name: "Phone microphone", level: 0 }, headset: { name: "Headset microphone", level: 0 } };
  render(<App />);
  fireEvent.click(screen.getByText("Settings"));
  click("Test microphone inputs");
  expect(screen.getByRole("dialog", { name: "Microphone input test" })).toBeTruthy();
  expect(action).not.toHaveBeenCalled();
  click("Start 15-second test");
  expect(action).toHaveBeenLastCalledWith("startMicTest", "");
  Object.assign(data.micTest, { state: "complete", canReplay: true });
  refresh();
  click("Replay phone mic");
  expect(action).toHaveBeenLastCalledWith("replayPhoneMic", "");
  click("Replay headset mic");
  expect(action).toHaveBeenLastCalledWith("replayHeadsetMic", "");
  click("Close");
  expect(action).toHaveBeenLastCalledWith("clearMicTest", "");
});

it("labels individual receiver channels and shows one replay for mono audio", () => {
  const mic = { state: "idle", message: null, canReplay: false, channels: 2,
    phone: { name: "Left channel", level: 0 }, headset: { name: "Right channel", level: 0 } } as const;
  data.micTest = mic;
  data.microphones = { selected: "system", active: null, options: [{ id: "usb", name: "Lavalier receiver", receiver: true }] };
  render(<App />);
  fireEvent.click(screen.getByText("Settings"));
  click("Test microphone inputs");
  fireEvent.change(screen.getByRole("combobox", { name: "Inputs" }), { target: { value: "receiver" } });
  fireEvent.change(screen.getByRole("combobox", { name: "Receiver" }), { target: { value: "usb" } });
  fireEvent.change(screen.getByRole("textbox", { name: "Left participant" }), { target: { value: "Jamie" } });
  click("Start 15-second test");
  expect(action).toHaveBeenLastCalledWith("startReceiverTest", "usb");
  data.micTest = { ...mic, state: "complete", canReplay: true, canReplaySecond: false, channels: 1 };
  refresh();
  click("Replay Jamie");
  expect(action).toHaveBeenLastCalledWith("replayPhoneMic", "");
  expect(screen.queryByRole("button", { name: "Replay right channel" })).toBeNull();
});

it("confirms both inputs in the real visit flow", () => {
  data.microphones = { selected: "both", both: true, active: null, options: [] };
  render(<App />);
  click("New visit");
  fireEvent.change(screen.getByRole("textbox", { name: /Headset input name/ }), { target: { value: "Jamie" } });
  click("Confirm both mics and start");
  expect(action).toHaveBeenLastCalledWith("start", '["","Jamie"]');
});
