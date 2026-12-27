import { isMac } from "./platform";

/** True when a keystroke should be left to a text field / editable control. */
export function isTypingTarget(t: EventTarget | null): boolean {
  const el = t as HTMLElement | null;
  if (!el || !el.tagName) return false;
  const tag = el.tagName;
  if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return true;
  if (el.isContentEditable) return true;
  return false;
}

/** True when a modal surface (dialog / menu) currently owns the keyboard. */
export function overlayOpen(): boolean {
  return !!document.querySelector('[role="dialog"][data-state="open"], [role="menu"][data-state="open"], [role="alertdialog"][data-state="open"]');
}

/** Plain key with no modifiers (Shift allowed when `shift` is true). */
export function plain(e: KeyboardEvent, shift = false): boolean {
  return !e.ctrlKey && !e.metaKey && !e.altKey && (shift || !e.shiftKey);
}

export const MODIFIER_CODES = new Set(["ControlLeft", "ControlRight", "ShiftLeft", "ShiftRight", "AltLeft", "AltRight", "MetaLeft", "MetaRight"]);

/** KeyboardEvent -> Tauri accelerator, or null when it isn't a usable global shortcut. */
export function acceleratorFromEvent(e: Pick<KeyboardEvent, "code" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey">, mac = isMac()): string | null {
  if (MODIFIER_CODES.has(e.code)) return null;
  const mods: string[] = [];
  if (mac ? e.metaKey : e.ctrlKey) mods.push("CommandOrControl");
  if (mac && e.ctrlKey) mods.push("Control");
  if (e.altKey) mods.push("Alt");
  if (e.shiftKey) mods.push("Shift");
  let key: string | null = null;
  const c = e.code;
  if (/^Key[A-Z]$/.test(c)) key = c.slice(3);
  else if (/^Digit\d$/.test(c)) key = c.slice(5);
  else if (/^F([1-9]|1[0-9]|2[0-4])$/.test(c)) key = c;
  else if (["Backquote", "Minus", "Equal", "BracketLeft", "BracketRight", "Backslash", "Semicolon", "Quote", "Comma", "Period", "Slash", "Space", "Insert", "Home", "End", "PageUp", "PageDown", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Pause"].includes(c)) key = c;
  if (!key) return null;
  const isF = /^F\d+$/.test(key);
  // A global shortcut needs Ctrl/Cmd or Alt (or be a function key) so it can't eat normal typing.
  if (!isF && !mods.some((m) => m === "CommandOrControl" || m === "Alt" || m === "Control")) return null;
  return [...mods, key].join("+");
}
