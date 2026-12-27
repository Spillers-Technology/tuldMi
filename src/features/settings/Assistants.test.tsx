// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { ConfirmProvider } from "../../components/ui/Confirm";
import { ToastProvider } from "../../components/ui/Toast";
import { TauriBackend } from "../../lib/ipc/tauri";
import { DEFAULT_SETTINGS, type Settings } from "../../lib/ipc/types";
import { AppStore } from "../../state/store";
import { StoreProvider } from "../../state/hooks";
import { PrivacySection } from "./sections";

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

function renderPrivacy(exe: string) {
  const updateSettings = vi.fn(async (settings: Settings) => settings);
  const backend = Object.assign(new TauriBackend(), {
    updateSettings,
    mcpServerPath: async () => exe,
  });
  const store = new AppStore(backend);
  store.settings.set({ ...DEFAULT_SETTINGS });
  render(<StoreProvider store={store}>
    <ToastProvider>
      <ConfirmProvider><PrivacySection /></ConfirmProvider>
    </ToastProvider>
  </StoreProvider>);
  return { store, updateSettings };
}

it.each([
  ["C:\\Users\\O'Brien\\App Data\\tuldmi.exe", "'C:\\Users\\O''Brien\\App Data\\tuldmi.exe'"],
  ["/Applications/tuldMi.app/Contents/MacOS/tuldmi", "'/Applications/tuldMi.app/Contents/MacOS/tuldmi'"],
  ["/usr/bin/tuldmi", "'/usr/bin/tuldmi'"],
])("shows a single executable and a separate MCP argument for %s", async (exe, quoted) => {
  const { updateSettings } = renderPrivacy(exe);
  await screen.findByText(`claude mcp add tuldmi -- ${quoted} mcp`);
  expect(updateSettings).not.toHaveBeenCalled();
});

it("keeps consent explicit and revokes every assistant permission", async () => {
  const { store, updateSettings } = renderPrivacy("/usr/bin/tuldmi");
  const toggle = await screen.findByLabelText("Let AI assistants read your history");
  fireEvent.click(toggle);
  await screen.findByRole("dialog", { name: "Let AI assistants read your history?" });
  screen.getByText(/single-input phone imports/);
  expect(updateSettings).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Turn on" }));
  await waitFor(() => expect(store.settings.get()?.mcp).toMatchObject({
    enabled: true, includeRemote: false, allowAudio: false,
  }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  fireEvent.click(screen.getByLabelText("Include the other side (Remote)"));
  const include = await screen.findByRole("button", { name: "Include Remote" });
  screen.getByText(/mixed phone conversations.*AI provider/);
  expect(store.settings.get()?.mcp.includeRemote).toBe(false);
  fireEvent.click(include);
  await waitFor(() => expect(store.settings.get()?.mcp.includeRemote).toBe(true));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  fireEvent.click(screen.getByLabelText("Share audio"));
  await waitFor(() => expect(store.settings.get()?.mcp.allowAudio).toBe(true));
  fireEvent.click(toggle);
  await waitFor(() => expect(store.settings.get()?.mcp).toMatchObject({
    enabled: false, includeRemote: false, allowAudio: false,
  }));
});
