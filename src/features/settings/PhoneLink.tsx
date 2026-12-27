import { invoke, isTauri } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import { Button } from "../../components/ui/Button";
import { errorMessage } from "../../lib/ipc/backend";
import { SectionHeader } from "./parts";

type Pairing = { host: string; qrSvg: string };
type Status =
  | { state: "waiting" | "receiving" | "expired" | "cancelled" }
  | { state: "failed"; message: string }
  | { state: "received"; receipt: { clips: number; alreadyReceived: boolean } };

export function PhoneLink() {
  const [address, setAddress] = useState("");
  const [pairing, setPairing] = useState<Pairing | null>(null);
  const [status, setStatus] = useState<Status | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [previousLibrary, setPreviousLibrary] = useState(false);
  const [importResult, setImportResult] = useState<string | null>(null);

  useEffect(() => {
    if (!isTauri()) return;
    let mounted = true;
    void invoke<boolean>("previous_phone_library_available").then(available => { if (mounted) setPreviousLibrary(available); }).catch(() => {});
    async function refresh() {
      try {
        const current = await invoke<Status | null>("phone_link_status");
        if (mounted) setStatus(current);
      } catch (e) {
        if (mounted) setError(errorMessage(e));
      }
    }
    void refresh();
    const timer = window.setInterval(() => void refresh(), 1000);
    return () => {
      mounted = false;
      window.clearInterval(timer);
    };
  }, []);

  async function start() {
    setBusy(true);
    setError(null);
    try {
      setPairing(await invoke<Pairing>("start_phone_link", { address }));
      setStatus({ state: "waiting" });
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  }

  async function cancel() {
    setBusy(true);
    try {
      await invoke("cancel_phone_link");
      setPairing(null);
      setStatus(null);
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  }

  async function importPrevious() {
    setBusy(true);
    setError(null);
    try {
      const result = await invoke<{ imported: number; alreadyReceived: number; unavailable: number }>("import_previous_phone_library");
      setImportResult(`Copied ${result.imported} visits. ${result.alreadyReceived} already in this library. ${result.unavailable} couldn’t be copied.`);
    } catch (e) { setError(errorMessage(e)); }
    finally { setBusy(false); }
  }

  const receiving = status?.state === "receiving";
  const waiting = status?.state === "waiting";

  return (
    <>
      <SectionHeader
        title="Receive a phone visit"
        description="Connect both devices to the same Wi-Fi. Open a finished visit on your phone, choose Send to desktop, then scan the code shown here."
      />
      <div className="space-y-4">
        <label className="block max-w-xs text-sm">
          Desktop IP address (optional)
          <input
            className="mt-1 block w-full rounded-md border border-line-soft bg-transparent p-2"
            value={address}
            onChange={(event) => setAddress(event.target.value)}
            placeholder="Automatic"
            disabled={receiving}
          />
        </label>
        <div className="flex flex-wrap gap-2">
          <Button disabled={!isTauri() || busy || receiving} onClick={() => void start()}>
            {waiting ? "Create a new code" : "Create pairing code"}
          </Button>
          {waiting && <Button disabled={busy} onClick={() => void cancel()}>Cancel pairing</Button>}
        </div>
        {waiting && pairing && (
          <div>
            <img
              alt="Scan this QR code from tuldMi on your phone"
              className="mb-2 block w-80 max-w-full bg-white"
              src={`data:image/svg+xml;base64,${btoa(pairing.qrSvg)}`}
            />
            <p className="text-sm text-muted">Waiting on {pairing.host}. This code expires in five minutes.</p>
          </div>
        )}
        <div className="space-y-2 text-sm" aria-live="polite">
          {receiving && <p>Receiving visit. Keep both apps open until the transfer finishes.</p>}
          {status?.state === "received" && (
            <p>{status.receipt.alreadyReceived
              ? status.receipt.clips === 0
                ? "This visit was received previously. Its clips have since been deleted."
                : "This visit is already in your library."
              : `Visit saved with ${status.receipt.clips} audio clips.`}</p>
          )}
          {status?.state === "expired" && <p>Pairing code expired. Create a fresh code to try again.</p>}
          {status?.state === "failed" && <p>{status.message}</p>}
          {error && <p role="alert">{error}</p>}
        </div>
        <p className="text-sm text-muted">
          Phone visits use local transcription. Select a downloaded local model in Transcription to process them.
        </p>
        {previousLibrary && <div>
          <Button disabled={busy || receiving} onClick={() => void importPrevious()}>Copy previous Phone Link visits</Button>
          {importResult && <p role="status" className="mt-2 text-sm">{importResult}</p>}
        </div>}
      </div>
    </>
  );
}
