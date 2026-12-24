import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import type { EventCallback, UnlistenFn } from "@tauri-apps/api/event";
import { errorMessage } from "@/lib/platform";

export function useLoad<T>(fn: () => Promise<T>, key?: string | number) {
  const [data, setData] = useState<T | undefined>(undefined);
  const [error, setError] = useState<string | null>(null);
  const fnRef = useRef(fn);
  useLayoutEffect(() => {
    fnRef.current = fn;
  });
  const newest = useRef(0);
  const reload = useCallback(async () => {
    // Answers can arrive out of order. Only the newest question's counts.
    const mine = ++newest.current;
    try {
      const got = await fnRef.current();
      if (mine !== newest.current) return;
      setData(got);
      setError(null);
    } catch (e) {
      if (mine === newest.current) setError(errorMessage(e));
    }
  }, []);
  useEffect(() => {
    void reload();
  }, [reload, key]);
  return { data, error, reload, setData };
}

type Listenable<T> = { listen: (cb: EventCallback<T>) => Promise<UnlistenFn> };

export function useEvent<T>(event: Listenable<T>, cb: (payload: T) => void) {
  const cbRef = useRef(cb);
  useLayoutEffect(() => {
    cbRef.current = cb;
  });
  useEffect(() => {
    let off: UnlistenFn | undefined;
    let dead = false;
    event
      .listen((e) => cbRef.current(e.payload))
      .then((un) => (dead ? un() : (off = un)))
      .catch(() => {});
    return () => {
      dead = true;
      off?.();
    };
  }, [event]);
}

/** Gives the keyboard to the first element that matches a selector, once a render has drawn it. */
export function useFocusNext(): (selector: string) => void {
  const next = useRef<string | null>(null);
  useEffect(() => {
    const el = next.current && document.querySelector<HTMLElement>(next.current);
    if (!el) return;
    next.current = null;
    el.focus();
  });
  return useCallback((selector: string) => {
    next.current = selector;
  }, []);
}
