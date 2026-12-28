import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useBackend } from "../../state/hooks";
import { useAppVersion } from "../../lib/version";
import { Button } from "../../components/ui/Button";
import { Group, Row, SectionHeader } from "./parts";

const DESKTOP_GUIDE = "https://spillerstech.us/tuldMi/#download";

export function UpdatesSection() {
  const desktop = useBackend().kind === "tauri";
  const version = useAppVersion(desktop);
  const [opening, setOpening] = useState(false);
  const [status, setStatus] = useState<string>();

  async function checkNow() {
    setOpening(true);
    setStatus(undefined);
    try {
      await invoke("open_update_guide");
      setStatus("Desktop download guide sent to your browser.");
    } catch {
      setStatus("Couldn't open the desktop download guide. Open the address below in your browser.");
    } finally {
      setOpening(false);
    }
  }

  return <>
    <SectionHeader title="Updates" description={`Current version ${version}`} />
    <Group footer="Opening the guide shares normal browser connection information with the product site and GitHub when you follow its release links.">
      <Row label="Manual checks" description="Open the desktop download guide to check available packages and release notes.">
        {desktop
          ? <Button size="sm" variant="secondary" disabled={opening} onClick={() => void checkNow()}>{opening ? "Opening…" : "Check now"}</Button>
          : <a href={DESKTOP_GUIDE} target="_blank" rel="noreferrer" className="text-accent-text underline">Check now</a>}
      </Row>
      <Row label="Background checks and automatic installation" description="A signed desktop update feed and verified upgrades are required." />
    </Group>
    <p className="text-sm text-muted">Choose the package for your system and existing installation. If a package manager installed tuldMi, use it to update.</p>
    {status && <p role="status" className="mt-3 text-sm text-muted">{status}</p>}
    {desktop && <p className="mt-3 select-all break-all text-sm text-muted">{DESKTOP_GUIDE}</p>}
  </>;
}
