import { createContext, useCallback, useContext, useMemo, useState } from "react";
import type { ReactNode } from "react";
import { navigate, parseHash } from "../lib/router";

interface UiState {
  selectedId: string | null;
  expanded: Set<string>;
  flashId: string | null;
  /** Bumped to ask the timeline to scroll the selected event into view. */
  revealSeq: number;
  /** Repeat a timeline navigation when the URL already names the target. */
  routeRetrySeq: number;
  paletteOpen: boolean;
  shortcutsOpen: boolean;
  /** Timeline range from the anchor event to `rangeTo` (inclusive). */
  rangeAnchor: string | null;
  rangeTo: string | null;
}

interface UiApi extends UiState {
  select(id: string | null, opts?: { reveal?: boolean }): void;
  toggleExpanded(id: string, force?: boolean): void;
  openEvent(id: string): void;
  /** Select, expand, scroll to and flash an event after loading it. */
  jumpTo(id: string): void;
  setPaletteOpen(v: boolean): void;
  setShortcutsOpen(v: boolean): void;
  /** Extend a range from the selected event (or `id` itself) to `id`. */
  selectRange(id: string, opts?: { reveal?: boolean }): void;
  clearRange(): void;
}

const Ctx = createContext<UiApi | null>(null);

export function UiProvider({ children, initial }: { children: ReactNode; initial?: Partial<UiState> }) {
  const [state, setState] = useState<UiState>({
    selectedId: null,
    expanded: new Set(),
    flashId: null,
    revealSeq: 0,
    routeRetrySeq: 0,
    paletteOpen: false,
    shortcutsOpen: false,
    rangeAnchor: null,
    rangeTo: null,
    ...initial,
  });

  const select = useCallback((id: string | null, opts?: { reveal?: boolean }) => {
    setState((s) => ({ ...s, selectedId: id, revealSeq: opts?.reveal ? s.revealSeq + 1 : s.revealSeq, rangeAnchor: null, rangeTo: null }));
  }, []);
  const selectRange = useCallback((id: string, opts?: { reveal?: boolean }) => {
    setState((s) => ({
      ...s,
      rangeAnchor: s.rangeAnchor ?? s.selectedId ?? id,
      rangeTo: id,
      selectedId: id,
      revealSeq: opts?.reveal ? s.revealSeq + 1 : s.revealSeq,
    }));
  }, []);
  const clearRange = useCallback(() => setState((s) => (s.rangeAnchor ? { ...s, rangeAnchor: null, rangeTo: null } : s)), []);
  const toggleExpanded = useCallback((id: string, force?: boolean) => {
    setState((s) => {
      const next = new Set(s.expanded);
      const open = force ?? !next.has(id);
      if (open) next.add(id);
      else next.delete(id);
      return { ...s, expanded: next };
    });
  }, []);
  const openEvent = useCallback((id: string) => {
    const route = parseHash(window.location.hash);
    if (route.view === "timeline" && route.eventId === id) {
      // The prior load may have been interrupted. Repeat the route's normal
      // load-and-reveal path even when the browser won't fire hashchange.
      setState((s) => ({ ...s, routeRetrySeq: s.routeRetrySeq + 1 }));
    } else {
      navigate(`/timeline/${encodeURIComponent(id)}`);
    }
  }, []);
  const jumpTo = useCallback((id: string) => {
    setState((s) => {
      const next = new Set(s.expanded);
      next.add(id);
      return { ...s, selectedId: id, expanded: next, flashId: id, revealSeq: s.revealSeq + 1, paletteOpen: false, rangeAnchor: null, rangeTo: null };
    });
    setTimeout(() => setState((s) => (s.flashId === id ? { ...s, flashId: null } : s)), 1900);
  }, []);
  const setPaletteOpen = useCallback((v: boolean) => setState((s) => ({ ...s, paletteOpen: v })), []);
  const setShortcutsOpen = useCallback((v: boolean) => setState((s) => ({ ...s, shortcutsOpen: v })), []);

  const api = useMemo(
    () => ({ ...state, select, toggleExpanded, openEvent, jumpTo, setPaletteOpen, setShortcutsOpen, selectRange, clearRange }),
    [state, select, toggleExpanded, openEvent, jumpTo, setPaletteOpen, setShortcutsOpen, selectRange, clearRange],
  );
  return <Ctx.Provider value={api}>{children}</Ctx.Provider>;
}

export function useUi(): UiApi {
  const c = useContext(Ctx);
  if (!c) throw new Error("UiProvider missing");
  return c;
}
