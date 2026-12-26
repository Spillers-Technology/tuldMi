/** Retire pending and prepared text on a newer clipboard request or a history deletion. */
export const CLIPBOARD_INTENT = "tuldmi:clipboard-intent";

export function retirePreparedTranscript() {
  window.dispatchEvent(new Event(CLIPBOARD_INTENT));
}
