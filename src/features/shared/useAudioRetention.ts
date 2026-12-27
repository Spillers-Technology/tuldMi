import { useState } from "react";
import { useConfirm } from "../../components/ui/Confirm";
import { useToast } from "../../components/ui/Toast";
import { errorMessage } from "../../lib/ipc/backend";
import type { Retention } from "../../lib/ipc/types";
import { useSettings } from "../../state/hooks";

// Both Settings and the setup wizard can change retention on an existing library.
export function useAudioRetention() {
  const { settings, patch } = useSettings();
  const confirm = useConfirm();
  const toast = useToast();
  const [saving, setSaving] = useState(false);
  const retention = settings?.retention;

  async function choose(next: Retention) {
    if (!retention || saving || next === retention) return;
    if (next === "deleteAfterTranscription" && !await confirm({
      title: "Delete all completed local audio?",
      message: "This permanently deletes local audio for every completed transcription, including older recordings you never shared and recordings whose shared copies were deleted or expired. You could lose the only playable copy. Future audio is deleted after transcription. Local transcripts are kept.",
      confirmLabel: "Delete completed audio",
      danger: true,
    })) return;
    setSaving(true);
    try {
      await patch({ retention: next });
    } catch (e) {
      toast.show({ level: "error", title: "Couldn't save retention", message: errorMessage(e) });
    } finally {
      setSaving(false);
    }
  }

  return { retention, saving, choose };
}
