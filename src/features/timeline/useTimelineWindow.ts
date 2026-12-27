import { defaultRangeExtractor, useVirtualizer, type Range } from "@tanstack/react-virtual";
import { useCallback, useLayoutEffect, useMemo, useRef, useState } from "react";
import { layoutRows, type TimelineIndex } from "./timelineRows";

export const BOTTOM_SLACK = 64;
const HEIGHTS = { day: 88, conversation: 36, gap: 44, music: 38, event: 64 };

interface Selection {
  selectedId: string | null;
  flashId: string | null;
  expanded: Set<string>;
  revealSeq: number;
}

/** Keep open runs outside recycled rows. Ordinary selection changes don't invalidate the layout. */
export function useTimelineWindow(model: TimelineIndex, ui: Selection, range: { start: number; end: number } | null, hasMore: boolean) {
  const scroller = useRef<HTMLDivElement>(null);
  const [manual, setManual] = useState(() => new Set<string>());
  const toggle = (key: string) => setManual((prev) => {
    const next = new Set(prev);
    if (!next.delete(key)) next.add(key);
    return next;
  });
  const required = useMemo(() => {
    const keys = new Set<string>();
    if (!model.runs.size) return keys;
    const add = (id: string | null) => {
      const run = id && model.music[model.byId.get(id) ?? -1];
      if (run) keys.add(run.key);
    };
    add(ui.selectedId);
    add(ui.flashId);
    ui.expanded.forEach(add);
    if (range) for (const run of model.runs.values()) {
      if (run.start <= range.end && run.end > range.start) keys.add(run.key);
    }
    return keys;
  }, [model, ui.selectedId, ui.flashId, ui.expanded, range]);
  const openKey = useMemo(() => JSON.stringify([...new Set([...manual, ...required])].sort()), [manual, required]);
  const opened = useMemo(() => new Set<string>(JSON.parse(openKey)), [openKey]);
  const { rows, positions, dayRows, dayAt } = useMemo(() => layoutRows(model, opened), [model, opened]);

  const virtual = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scroller.current,
    getItemKey: useCallback((i: number) => rows[i].key, [rows]),
    estimateSize: useCallback((i: number) => HEIGHTS[rows[i].kind], [rows]),
    overscan: 6,
    anchorTo: "end",
    followOnAppend: true,
    scrollEndThreshold: BOTTOM_SLACK,
    paddingStart: hasMore ? 48 : 104,
    paddingEnd: 80,
    rangeExtractor: useCallback((range: Range) => {
      const indices = defaultRangeExtractor(range);
      const header = dayRows[dayAt(range.startIndex)];
      if (header < indices[0]) indices.unshift(header);
      return indices;
    }, [dayAt, dayRows]),
  });
  const items = virtual.getVirtualItems();
  const active = dayAt(virtual.range?.startIndex ?? 0);
  const pinned = dayRows[active];
  const jumpDay = useCallback((index: number) => virtual.scrollToIndex(dayRows[index], { align: "start" }), [virtual, dayRows]);

  // The virtualizer anchors a normal prepend by the key at the scroll offset.
  // At the very top that key may be a day header which doesn't move as more
  // events arrive in the same day, or a conversation header which disappears.
  // In that case keep the first visible clip at its old distance from the top.
  const firstClip = useRef<{ id: string; start: number; offset: number } | null>(null);
  useLayoutEffect(() => {
    const previous = firstClip.current;
    firstClip.current = null;
    if (previous && model.byId.get(previous.id)) {
      const index = positions[model.byId.get(previous.id)!];
      const target = index === undefined ? undefined : virtual.getOffsetForIndex(index, "start");
      if (target) virtual.scrollToOffset(target[0] - previous.start + previous.offset);
    }
    const top = virtual.range?.startIndex ?? 0;
    const clip = positions[0];
    if (clip === undefined || top >= clip) return;
    const item = items.find((item) => item.index === clip);
    if (item) firstClip.current = {
      id: model.conversations[0].id,
      start: item.start,
      offset: scroller.current?.scrollTop ?? 0,
    };
  });

  const initial = useRef(false);
  const revealed = useRef(0);
  const focus = useRef<string | null>(null);
  const pendingJump = useRef<AbortController | null>(null);
  useLayoutEffect(() => {
    // A gesture can supersede either the history read or the wait for a virtual
    // row to mount. Programmatic scroll events from the jump itself don't count.
    const cancel = () => {
      focus.current = null;
      pendingJump.current?.abort();
      pendingJump.current = null;
    };
    const events = ["pointerdown", "keydown", "wheel"] as const;
    for (const event of events) window.addEventListener(event, cancel, { capture: true, passive: true });
    window.addEventListener("blur", cancel);
    return () => {
      for (const event of events) window.removeEventListener(event, cancel, true);
      window.removeEventListener("blur", cancel);
    };
  }, []);

  useLayoutEffect(() => {
    if (focus.current !== ui.selectedId || !rows.length) focus.current = null;
    if (!rows.length) {
      initial.current = false;
      return;
    }
    if (ui.selectedId && ui.revealSeq > revealed.current) {
      const index = positions[model.byId.get(ui.selectedId) ?? -1];
      if (index !== undefined) {
        revealed.current = ui.revealSeq;
        initial.current = true;
        focus.current = ui.selectedId;
        virtual.scrollToIndex(index, { align: "center" });
      }
    }
    if (!initial.current) {
      initial.current = true;
      virtual.scrollToEnd();
    }
    // A jump can land well outside the mounted window. Focus only after its row commits.
    if (focus.current && focus.current === ui.selectedId) {
      const node = scroller.current?.querySelector<HTMLElement>(`[data-event-id="${CSS.escape(focus.current)}"] [role=button]`);
      if (node) {
        focus.current = null;
        node.focus({ preventScroll: true });
      }
    }
  }, [items, model, positions, rows, ui.revealSeq, ui.selectedId, virtual]);
  return { virtual, items, scroller, rows, active, pinned, jumpDay, opened, required, toggle, pendingJump };
}
