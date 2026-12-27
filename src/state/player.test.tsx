// @vitest-environment jsdom
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act, cleanup, renderHook } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { requestAudio } from "../lib/ipc/audio";
import { DemoBackend } from "../lib/ipc/demo";
import { makeEvent } from "../lib/ipc/demoData";
import { TauriBackend } from "../lib/ipc/tauri";
import type { SpeechEvent } from "../lib/ipc/types";
import { StoreProvider } from "./hooks";
import { audioAvailability, PlayerProvider, usePlayer } from "./player";
import { AppStore } from "./store";

const blob = new Blob(["OggS"], { type: "audio/ogg" });
const createUrl = vi.fn((_blob: Blob) => "blob:recording");
const revokeUrl = vi.fn();

beforeEach(() => {
  createUrl.mockClear();
  revokeUrl.mockClear();
  vi.stubGlobal("URL", class extends URL {
    static createObjectURL = createUrl;
    static revokeObjectURL = revokeUrl;
  });
  vi.spyOn(HTMLMediaElement.prototype, "pause").mockImplementation(() => {});
  vi.spyOn(HTMLMediaElement.prototype, "load").mockImplementation(() => {});
  vi.spyOn(HTMLMediaElement.prototype, "play").mockResolvedValue(undefined);
});

afterEach(() => {
  cleanup();
  clearMocks();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

function withAudio(event = makeEvent("mic", "session", 0, [], "done", null, false)): SpeechEvent {
  return { ...event, audio: { assetId: "asset", path: "/private/audio/asset.enc", durationMs: 2000, bytes: 4, peaks: [] } };
}

function deferredAudio() {
  let resolve!: (result: Blob) => void;
  const promise = new Promise<Blob>((done) => { resolve = done; });
  return { promise, resolve };
}

function renderPlayer(backend = new DemoBackend({ still: true })) {
  const store = new AppStore(backend);
  const playbackAudio = vi.spyOn(backend, "playbackAudio").mockResolvedValue(blob);
  function Wrapper({ children }: { children: ReactNode }) {
    return <StoreProvider store={store}><PlayerProvider>{children}</PlayerProvider></StoreProvider>;
  }
  return { ...renderHook(usePlayer, { wrapper: Wrapper }), backend, playbackAudio };
}

const oggBytes = [79, 103, 103, 83, 0, 255];

it.each([
  { transport: "binary", response: Uint8Array.from(oggBytes).buffer },
  { transport: "postMessage fallback", response: oggBytes },
])("preserves Ogg bytes from Tauri's $transport transport", async ({ response }) => {
  const command = vi.fn(() => response);
  mockIPC(command);
  const recording = await new TauriBackend().playbackAudio("event-id");
  expect(command.mock.calls[0]?.slice(0, 2)).toEqual(["playback_audio", { id: "event-id" }]);
  expect(recording.type).toBe("audio/ogg");
  const buffer = await new Promise<ArrayBuffer>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(reader.result as ArrayBuffer);
    reader.onerror = () => reject(reader.error);
    reader.readAsArrayBuffer(recording);
  });
  expect([...new Uint8Array(buffer)]).toEqual(oggBytes);
});

it("preserves shared WAV bytes on the JSON fallback", async () => {
  const bytes = [82, 73, 70, 70, 0, 255];
  const command = vi.fn(() => bytes);
  mockIPC(command);
  const recording = await requestAudio("library_audio", "clip-id");
  expect(command.mock.calls[0]?.slice(0, 2)).toEqual(["library_audio", { id: "clip-id" }]);
  expect(recording.type).toBe("audio/wav");
  expect(recording.size).toBe(bytes.length);
});

it("loads only on playback and releases the URL on stop", async () => {
  const { backend, result, playbackAudio } = renderPlayer();
  const event = withAudio();
  expect(audioAvailability(event, backend)).toEqual({ ok: true });
  expect(playbackAudio).not.toHaveBeenCalled();

  await act(async () => {
    result.current.play(event, 1000);
    result.current.setRate(1.5);
  });
  expect(playbackAudio).toHaveBeenCalledExactlyOnceWith(event.id);
  expect(createUrl).toHaveBeenCalledExactlyOnceWith(blob);
  const audio = vi.mocked(HTMLMediaElement.prototype.play).mock.contexts[0] as HTMLAudioElement;
  expect(audio.currentTime).toBe(1);
  expect(audio.playbackRate).toBe(1.5);

  act(() => result.current.stop());
  expect(audio.hasAttribute("src")).toBe(false);
  expect(revokeUrl).toHaveBeenCalledExactlyOnceWith("blob:recording");
  expect(result.current.eventId).toBeNull();
});

it("discards a late recording after the user plays a different event", async () => {
  const { result, playbackAudio, unmount } = renderPlayer();
  const first = deferredAudio();
  playbackAudio.mockReturnValueOnce(first.promise);
  const second = withAudio();
  act(() => result.current.play(withAudio()));
  await act(async () => result.current.play(second));
  await act(async () => first.resolve(blob));

  expect(result.current.eventId).toBe(second.id);
  expect(createUrl).toHaveBeenCalledTimes(1);
  unmount();
  expect(revokeUrl).toHaveBeenCalledExactlyOnceWith("blob:recording");
});

it("releases completed playback and reloads only on replay", async () => {
  const { result, playbackAudio } = renderPlayer();
  const event = withAudio();
  await act(async () => result.current.play(event));
  const audio = vi.mocked(HTMLMediaElement.prototype.play).mock.contexts[0] as HTMLAudioElement;
  audio.currentTime = 2;
  act(() => audio.dispatchEvent(new Event("ended")));

  expect(revokeUrl).toHaveBeenCalledExactlyOnceWith("blob:recording");
  expect(result.current.currentMs).toBe(2000);
  expect(playbackAudio).toHaveBeenCalledExactlyOnceWith(event.id);
  await act(async () => result.current.toggle(event));
  expect(playbackAudio).toHaveBeenCalledTimes(2);
  expect(result.current.currentMs).toBe(0);
});

it("discards a pending recording after stop or unmount", async () => {
  const { result, unmount, playbackAudio } = renderPlayer();
  const stopped = deferredAudio();
  const unmounted = deferredAudio();
  playbackAudio.mockReturnValueOnce(stopped.promise).mockReturnValueOnce(unmounted.promise);
  act(() => result.current.play(withAudio()));
  act(() => result.current.stop());
  await act(async () => stopped.resolve(blob));
  act(() => result.current.play(withAudio()));
  unmount();
  await act(async () => unmounted.resolve(blob));
  expect(createUrl).not.toHaveBeenCalled();
});

it("releases expired audio and discards audio arriving after event deletion", async () => {
  const { backend, result, playbackAudio } = renderPlayer();
  const [stored] = await backend.listEvents(null, 1);
  const event = withAudio(stored);
  await act(async () => result.current.play(event));
  await act(async () => backend.deleteEventAudio(event.id));
  expect(result.current.eventId).toBeNull();
  expect(revokeUrl).toHaveBeenCalledExactlyOnceWith("blob:recording");

  const pending = deferredAudio();
  const another = withAudio();
  playbackAudio.mockReturnValueOnce(pending.promise);
  act(() => result.current.play(another));
  await act(async () => backend.deleteEvent(another.id));
  await act(async () => pending.resolve(blob));
  expect(result.current.eventId).toBeNull();
  expect(createUrl).toHaveBeenCalledTimes(1);
});
