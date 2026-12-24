import { invoke } from "@tauri-apps/api/core";
import { createContext, useCallback, useEffect, useRef, useState } from "react";
import type { AccountStatus } from "./accounts.ts";

/** The numbers come from the services, which refuse apps that ask too often. */
const REFRESH_MS = 5 * 60_000;
/** Coming back to the window, for example from signing in with the browser, asks sooner. */
const RETURN_MS = 60_000;

export interface Accounts {
  status?: AccountStatus;
  error: string;
  checking: boolean;
  checkedAt?: Date;
  /** Asks again. During a check, it asks once more after that one, which may have missed a change. */
  check(): Promise<void>;
}

/** The last answer, for panes that only show it. Asking stays in one place. */
export const AccountContext = createContext<AccountStatus | undefined>(undefined);

/** The accounts of this window's agents, kept up to date while the window is visible. */
export function useAccounts(): Accounts {
  const [status, setStatus] = useState<AccountStatus>();
  const [error, setError] = useState("");
  const [checking, setChecking] = useState(false);
  const [checkedAt, setCheckedAt] = useState<Date>();
  const last = useRef({ running: false, again: false, at: 0 });

  const check = useCallback(async () => {
    if (last.current.running) {
      last.current.again = true;
      return;
    }
    setChecking(true);
    do {
      last.current = { running: true, again: false, at: Date.now() };
      try {
        setStatus(await invoke<AccountStatus>("account_status"));
        setCheckedAt(new Date());
        setError("");
      } catch (error) {
        setError(String(error));
      }
    } while (last.current.again);
    last.current.running = false;
    setChecking(false);
  }, []);

  useEffect(() => {
    const checkAfter = (age: number) => {
      const { running, at } = last.current;
      if (!document.hidden && !running && Date.now() - at >= age) check();
    };
    checkAfter(0);
    const timer = setInterval(() => checkAfter(REFRESH_MS), REFRESH_MS / 5);
    const onReturn = () => checkAfter(RETURN_MS);
    window.addEventListener("focus", onReturn);
    document.addEventListener("visibilitychange", onReturn);
    return () => {
      clearInterval(timer);
      window.removeEventListener("focus", onReturn);
      document.removeEventListener("visibilitychange", onReturn);
    };
  }, [check]);

  return { status, error, checking, checkedAt, check };
}
