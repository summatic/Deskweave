import { useEffect, useRef } from "react";

const POLL_MS = 2000;

/** Calls `load` now and then every two seconds or `interval`, one call at a time, while `active`. */
export function usePolling(
  active: boolean,
  key: string,
  load: (isCurrent: () => boolean) => Promise<void>,
  interval = POLL_MS,
): void {
  const latest = useRef(load);
  latest.current = load;
  useEffect(() => {
    if (!active) return;
    let current = true;
    let timer: number | undefined;
    const tick = async () => {
      await latest.current(() => current);
      if (current) timer = window.setTimeout(tick, interval);
    };
    void tick();
    return () => {
      current = false;
      window.clearTimeout(timer);
    };
  }, [active, key, interval]);
}
