import { invoke } from "@tauri-apps/api/core";

/** Tauri's postMessage fallback sends binary responses as JSON byte arrays. */
export async function requestAudio(command: "playback_audio" | "library_audio", id: string): Promise<Blob> {
  const response = await invoke<ArrayBuffer | number[]>(command, { id });
  const bytes = Array.isArray(response) ? Uint8Array.from(response) : response;
  return new Blob([bytes], { type: command === "playback_audio" ? "audio/ogg" : "audio/wav" });
}
