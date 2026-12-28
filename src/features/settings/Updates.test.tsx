// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { UpdatesSection } from "./Updates";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("../../state/hooks", () => ({ useBackend: () => ({ kind: "tauri" }) }));
vi.mock("../../lib/version", () => ({ useAppVersion: () => "0.8.0" }));

beforeEach(() => { vi.mocked(invoke).mockReset(); });
afterEach(cleanup);

it("opens the fixed desktop download guide only on request", async () => {
  vi.mocked(invoke).mockResolvedValue(undefined);
  render(<UpdatesSection />);
  expect(screen.getByText("Current version 0.8.0")).toBeTruthy();
  expect(invoke).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Check now" }));
  expect(invoke).toHaveBeenCalledExactlyOnceWith("open_update_guide");
  expect((await screen.findByRole("status")).textContent).toContain("sent to your browser");
});

it("reports operating system browser-launch failure", async () => {
  vi.mocked(invoke).mockRejectedValue(new Error("fixture offline"));
  render(<UpdatesSection />);
  fireEvent.click(screen.getByRole("button", { name: "Check now" }));
  expect((await screen.findByRole("status")).textContent).toContain("Couldn't open");
  expect(screen.getByText("https://spillerstech.us/tuldMi/#download")).toBeTruthy();
});
