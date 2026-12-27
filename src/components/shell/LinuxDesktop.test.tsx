// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { DemoBackend } from "../../lib/ipc/demo";
import { DEFAULT_SETTINGS } from "../../lib/ipc/types";
import { StoreProvider } from "../../state/hooks";
import { AppStore } from "../../state/store";
import { StartupSection } from "../../features/settings/sections";
import { SourceCard } from "../../features/shared/SourceCard";
import { ToastProvider } from "../ui/Toast";
import { TooltipProvider } from "../ui/Tooltip";
import { CaptureBar } from "./CaptureBar";

vi.mock("../viz/LiveMeter", () => ({ LiveMeter: () => null }));
vi.mock("../viz/RecordingIndicator", () => ({ RecordingIndicator: () => null }));

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

it.each(["Linux x86_64", "Win32", "MacIntel"])("uses a window shortcut only on Linux (%s)", async (platform) => {
  vi.spyOn(navigator, "platform", "get").mockReturnValue(platform);
  const backend = new DemoBackend({ empty: true, still: true });
  const pause = vi.spyOn(backend, "setPaused");
  const store = new AppStore(backend);
  store.settings.set(DEFAULT_SETTINGS);
  store.status.set(await backend.getStatus());
  render(<StoreProvider store={store}><TooltipProvider><ToastProvider>
    <StartupSection />
    <CaptureBar />
  </ToastProvider></TooltipProvider></StoreProvider>);

  const key = { code: "Backquote", ctrlKey: true, shiftKey: true };
  await act(async () => { fireEvent.keyDown(document.body, key); });
  await act(async () => { fireEvent.keyDown(document.body, { ...key, repeat: true }); });
  if (platform.startsWith("Linux")) {
    expect(screen.getByText(/Closing the window stops recording/)).toBeTruthy();
    expect(pause).toHaveBeenCalledTimes(1);
    expect(pause).toHaveBeenCalledWith(true);
  } else {
    expect(screen.getByText(/Closing the window never stops recording/)).toBeTruthy();
    expect(pause).not.toHaveBeenCalled();
  }
});

it("shows selectable Linux output monitors and sends the selected device id", async () => {
  vi.spyOn(navigator, "platform", "get").mockReturnValue("Linux aarch64");
  const change = vi.fn();
  const store = new AppStore(new DemoBackend({ empty: true, still: true }));
  render(<StoreProvider store={store}>
    <SourceCard source="system" settings={DEFAULT_SETTINGS} devices={[
      { id: "speakers", name: "Speakers", kind: "output", isDefault: true },
      { id: "usb", name: "USB Headset", kind: "output", isDefault: false },
      { id: "mic", name: "USB Microphone", kind: "input", isDefault: true },
    ]} onChange={change} metersExpected demo={false} />
  </StoreProvider>);
  expect(screen.getByText(/PulseAudio or PipeWire/)).toBeTruthy();
  fireEvent.keyDown(screen.getByRole("button", { name: /Output device to capture.*Speakers/ }), { key: "Enter" });
  fireEvent.click(await screen.findByRole("menuitemradio", { name: "USB Headset" }));
  expect(change).toHaveBeenCalledWith({ systemDeviceId: "usb" });
});
