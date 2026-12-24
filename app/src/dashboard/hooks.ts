import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import type { DependencyList } from "react";
import type { EventCallback, UnlistenFn } from "@tauri-apps/api/event";
import { errorMessage } from "@/lib/platform";

export function useLoad<T>(fn: () => Promise<T>, deps: DependencyList = []) {
  const [data, setData] = useState<T | undefined>(undefined);
  const [error, setError] = useState<string | null>(null);
  const fnRef = useRef(fn);
  useLayoutEffect(() => {
    fnRef.current = fn;
  });
  const reload = useCallback(async () => {
    try {
      setData(await fnRef.current());
      setError(null);
    } catch (e) {
      setError(errorMessage(e));
    }
  }, []);
  useEffect(() => {
    void reload();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, deps);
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
