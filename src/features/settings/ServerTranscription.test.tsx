// @vitest-environment jsdom
import { afterEach, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { TauriBackend } from "../../lib/ipc/tauri";
import { DEFAULT_SETTINGS } from "../../lib/ipc/types";
import type { Settings } from "../../lib/ipc/types";
import { StoreProvider } from "../../state/hooks";
import { AppStore } from "../../state/store";
import { ServerTranscription } from "./ServerTranscription";

function renderSettings(platform: string) {
  vi.spyOn(navigator, "platform", "get").mockReturnValue(platform);
  const hasKey = vi.fn(async () => false);
  const setKey = vi.fn(async (_key: string) => {});
  const backend = Object.assign(new TauriBackend(), { hasTranscriptionApiKey: hasKey, setTranscriptionApiKey: setKey });
  render(<StoreProvider store={new AppStore(backend)}>
    <ServerTranscription settings={DEFAULT_SETTINGS} save={vi.fn()} />
  </StoreProvider>);
  return { hasKey, setKey };
}

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

it("requires saved sharing and server changes before signing in, including while saving optimistically", async () => {
  vi.spyOn(navigator, "platform", "get").mockReturnValue("MacIntel");
  const remote = { authentication: "authentik" as const, endpoint: "https://fixture.invalid", issuer: "https://auth.invalid",
    clientId: "test", model: "base.en", libraryDevice: "Work" };
  const begin = vi.fn(async () => ({ userCode: "test", verificationUri: "https://auth.invalid", interval: 10, expiresIn: 60 }));
  const store = new AppStore(Object.assign(new TauriBackend(), { beginRemoteSignIn: begin }));
  let finish!: (ok: boolean) => void;
  const saving = new Promise<boolean>((resolve) => { finish = resolve; });
  const save = vi.fn((_patch: Partial<Settings>) => saving);
  const view = (settings: Settings) => <StoreProvider store={store}>
    <ServerTranscription settings={settings} save={save} />
  </StoreProvider>;
  const { rerender } = render(view({ ...DEFAULT_SETTINGS, remoteTranscription: remote }));
  const login = screen.getByRole("button", { name: "Sign in with Authentik" }) as HTMLButtonElement;
  fireEvent.click(screen.getByRole("checkbox", { name: /Keep queued/ }));
  expect(screen.getByText("Shared library is on.")).toBeTruthy();
  expect(screen.getByText(/Unsaved changes/)).toBeTruthy();
  expect(login.disabled).toBe(true);
  fireEvent.click(login);
  expect(begin).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Save server changes" }));
  const updated = { ...remote, libraryDevice: undefined };
  expect(save).toHaveBeenCalledWith({ remoteTranscription: updated });
  rerender(view({ ...DEFAULT_SETTINGS, remoteTranscription: updated }));
  expect(login.disabled).toBe(true);
  expect(screen.getByText(/Saving transcription settings/)).toBeTruthy();
  expect(screen.queryByText("Shared library is off.")).toBeNull();
  await act(async () => { finish(true); });
  expect(screen.getByText("Shared library is off.")).toBeTruthy();
  expect(login.disabled).toBe(false);
  const endpoint = screen.getByLabelText("Transcription URL");
  fireEvent.change(endpoint, { target: { value: "https://other.invalid" } });
  expect(login.disabled).toBe(true);
  fireEvent.change(endpoint, { target: { value: remote.endpoint } });
  fireEvent.click(login);
  await screen.findByText(/Waiting for approval/);
  expect(begin).toHaveBeenCalledTimes(1);
  expect(endpoint.matches(":disabled")).toBe(true);
});

it("preserves Windows key saving and enables uploads only after a key is saved", async () => {
  const { setKey } = renderSettings("Win32");
  const enable = screen.getByRole("button", { name: "Enable OpenAI uploads" }) as HTMLButtonElement;
  expect(enable.disabled).toBe(true);
  fireEvent.change(screen.getByPlaceholderText("Paste your API key"), { target: { value: "sk-public-test-placeholder" } });
  fireEvent.click(screen.getByRole("button", { name: "Save API key" }));
  await waitFor(() => expect(setKey).toHaveBeenCalledWith("sk-public-test-placeholder"));
  await waitFor(() => expect(enable.disabled).toBe(false));
});

it.each([
  ["MacIntel", "On a Mac, use local Metal processing"],
  ["Linux x86_64", "On Linux, use local transcription"],
])("defaults to server sign-in and disables unsupported key actions on %s", async (platform, help) => {
  const { hasKey, setKey } = renderSettings(platform);
  expect((screen.getByRole("button", { name: "Enable server uploads" }) as HTMLButtonElement).disabled).toBe(false);
  fireEvent.keyDown(screen.getByRole("button", { name: /^Transcription service/ }), { key: "Enter" });
  fireEvent.click(await screen.findByRole("menuitemradio", { name: "OpenAI · API key" }));
  expect((screen.getByPlaceholderText("API-key storage requires Windows") as HTMLInputElement).disabled).toBe(true);
  expect((screen.getByRole("button", { name: "Save API key" }) as HTMLButtonElement).disabled).toBe(true);
  expect((screen.getByRole("button", { name: "Enable OpenAI uploads" }) as HTMLButtonElement).disabled).toBe(true);
  expect(screen.getByText(help, { exact: false })).toBeTruthy();
  expect(hasKey).not.toHaveBeenCalled();
  expect(setKey).not.toHaveBeenCalled();
});
