// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { ConfirmProvider } from "../../components/ui/Confirm";
import { ToastProvider } from "../../components/ui/Toast";
import { windowControls } from "../../lib/window";
import { TauriBackend } from "../../lib/ipc/tauri";
import { DEFAULT_SETTINGS, type Settings } from "../../lib/ipc/types";
import { StoreProvider } from "../../state/hooks";
import { AppStore } from "../../state/store";
import { Onboarding } from "../onboarding/Onboarding";
import { RetentionSection } from "./sections";

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

function renderRetention(shared: boolean, setup = false) {
  // Other tests use Tauri IPC mocks in the same JS environment.
  vi.spyOn(windowControls, "available").mockReturnValue(false);
  const updateSettings = vi.fn(async (settings: Settings) => settings);
  const backend = Object.assign(new TauriBackend(), {
    updateSettings,
    storageStats: async () => ({ dataDir: "Test folder", databaseBytes: 0, audioBytes: 0, audioFiles: 0,
      modelsBytes: 0, events: 0, transcribedEvents: 0, freeDiskBytes: null }),
  });
  const store = new AppStore(backend);
  store.settings.set({
    ...DEFAULT_SETTINGS,
    retention: "forever",
    remoteTranscription: shared ? {
      authentication: "authentik", endpoint: "https://fixture.invalid", issuer: "https://auth.invalid",
      model: "base.en", clientId: "test", libraryDevice: "Work",
    } : null,
  });
  render(<StoreProvider store={store}>
    <ToastProvider>
      <ConfirmProvider>{setup ? <Onboarding step={2} /> : <RetentionSection />}</ConfirmProvider>
    </ToastProvider>
  </StoreProvider>);
  return { store, updateSettings };
}

it.each([false, true])("confirms deleting existing and future local audio with sharing enabled = %s", async (shared) => {
  const { store, updateSettings } = renderRetention(shared);
  const remove = screen.getByRole("radio", { name: /Delete after transcription/ });
  expect(remove.textContent).toContain("older recordings never shared");
  expect(remove.textContent).toContain("shared copies were deleted or expired");
  fireEvent.click(remove);
  const dialog = await screen.findByRole("dialog", { name: "Delete all completed local audio?" });
  expect(dialog.textContent).toContain("only playable copy");
  expect(dialog.textContent).toContain("Local transcripts are kept");
  expect(store.settings.get()?.retention).toBe("forever");
  const cancel = within(dialog).getByRole("button", { name: "Cancel" });
  expect(document.activeElement).toBe(cancel);
  fireEvent.click(cancel);
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(updateSettings).not.toHaveBeenCalled();
  expect(remove.getAttribute("aria-checked")).toBe("false");

  fireEvent.click(remove);
  fireEvent.click(await screen.findByRole("button", { name: "Delete completed audio" }));
  await waitFor(() => expect(updateSettings).toHaveBeenCalledWith(expect.objectContaining({ retention: "deleteAfterTranscription" })));
  expect(remove.getAttribute("aria-checked")).toBe("true");
  fireEvent.click(remove);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(updateSettings).toHaveBeenCalledTimes(1);
});

it("protects existing history when setup is reopened", async () => {
  const { updateSettings } = renderRetention(true, true);
  await screen.findByText("Test folder");
  fireEvent.click(screen.getByRole("radio", { name: /Don't keep/ }));
  const dialog = await screen.findByRole("dialog", { name: "Delete all completed local audio?" });
  fireEvent.keyDown(dialog, { key: "Escape" });
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(updateSettings).not.toHaveBeenCalled();
});
