import { memo, useCallback, useLayoutEffect, useRef } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { DAY, dayLabel, startOfDay } from "../../lib/time";
import type { DaySummary } from "./timelineRows";

const HEIGHT = 54;

/** Keep a long rail scrollable independently. The model and timeline use oldest-first order. */
export const DayIndex = memo(function DayIndex({ days, peak, active, onJump }: {
  days: DaySummary[];
  peak: number;
  active: number;
  onJump: (index: number) => void;
}) {
  const rail = useRef<HTMLUListElement>(null);
  const virtual = useVirtualizer({
    count: days.length,
    getScrollElement: () => rail.current,
    getItemKey: useCallback((index: number) => days[days.length - index - 1].key, [days]),
    estimateSize: () => HEIGHT,
    overscan: 2,
  });
  const current = days.length - active - 1;
  const height = virtual.scrollRect?.height;
  useLayoutEffect(() => {
    if (height && current >= 0) virtual.scrollToIndex(current, { align: "auto" });
  }, [virtual, current, height]);
  const today = startOfDay(Date.now());
  const items = virtual.getVirtualItems();

  return (
    <nav aria-label="Days" className="absolute right-5 inset-y-5 hidden w-[184px] flex-col min-[1380px]:flex">
      <div className="caps mb-2 px-2 text-faint">Days</div>
      <ul ref={rail} className="min-h-0 overflow-y-auto overscroll-contain">
        <li aria-hidden style={{ height: items[0]?.start ?? 0 }} />
        {items.map(({ index }) => {
          const i = days.length - 1 - index;
          const d = days[i];
          const on = active === i;
          const label = dayLabel(d.at);
          const ago = Math.round((today - d.at) / DAY);
          return (
            <li key={d.key} style={{ height: HEIGHT }}>
              <button
                type="button"
                aria-current={on ? "true" : undefined}
                onClick={() => onJump(i)}
                className={`w-full rounded-md px-2 py-1.5 text-left transition-colors duration-[140ms] ${on ? "bg-selected" : "hover:bg-hover"}`}
              >
                <span className="flex items-baseline justify-between gap-2">
                  <span className={`truncate text-sm ${on ? "font-semibold text-text" : "text-muted"}`}>{ago > 6 ? label.detail : label.title}</span>
                  <span className="text-xs text-faint tnum">{d.count}</span>
                </span>
                <span className="mt-1 flex h-[14px] items-center gap-px" aria-hidden>
                  {d.hours.map((h, hIndex) => {
                    const m = h.mic / peak;
                    const s = h.system / peak;
                    return (
                      <span key={hIndex} className="flex h-full flex-1 flex-col justify-center gap-px">
                        <span className="w-full rounded-[1px] bg-me" style={{ height: m ? `${Math.max(28, Math.sqrt(m) * 50)}%` : 0, opacity: 0.75 }} />
                        <span className="w-full rounded-[1px] bg-remote" style={{ height: s ? `${Math.max(28, Math.sqrt(s) * 50)}%` : 0, opacity: 0.75 }} />
                        {!m && !s && <span className="h-px w-full bg-line" />}
                      </span>
                    );
                  })}
                </span>
              </button>
            </li>
          );
        })}
        <li aria-hidden style={{ height: virtual.getTotalSize() - (items.at(-1)?.end ?? 0) }} />
      </ul>
      <div className="mt-2 flex items-center gap-3 px-2 text-[10.5px] text-faint">
        <span className="flex items-center gap-1"><span className="h-1.5 w-1.5 rounded-full bg-me" />Me</span>
        <span className="flex items-center gap-1"><span className="h-1.5 w-1.5 rounded-full bg-remote" />Remote</span>
        <span className="ml-auto">24 h</span>
      </div>
    </nav>
  );
});
