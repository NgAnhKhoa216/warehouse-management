import { useCallback, useEffect, useRef, useState } from "react";
import { toast } from "sonner";
import { call, errorMessage } from "@/lib/api";
import type { ListParams, Page, Row } from "@/types";

/** Server-side paginated list with filters. Search is debounced. */
export function useList<T = Row>(method: string, initial: ListParams = {}, enabled = true) {
  const [params, setParams] = useState<ListParams>({ page: 1, page_size: 25, ...initial });
  const [data, setData] = useState<Page<T>>({ items: [], total: 0, page: 1, page_size: 25 });
  const [loading, setLoading] = useState(false);
  const [tick, setTick] = useState(0);
  const seq = useRef(0);
  const [debounced, setDebounced] = useState(params);

  useEffect(() => {
    const t = setTimeout(() => setDebounced(params), 250);
    return () => clearTimeout(t);
  }, [params]);

  useEffect(() => {
    if (!enabled) return;
    const my = ++seq.current;
    setLoading(true);
    const clean = Object.fromEntries(Object.entries(debounced).filter(([, v]) => v !== "" && v !== undefined && v !== null));
    call<Page<T>>(method, clean)
      .then((d) => my === seq.current && setData(d))
      .catch((e) => my === seq.current && toast.error(errorMessage(e)))
      .finally(() => my === seq.current && setLoading(false));
  }, [method, debounced, tick, enabled]);

  const set = useCallback((patch: ListParams) => {
    setParams((p) => ({ ...p, ...patch, page: "page" in patch ? patch.page : 1 }));
  }, []);
  const reload = useCallback(() => setTick((t) => t + 1), []);

  return { params, set, data, loading, reload };
}

/** One-shot fetch for non-paginated data. */
export function useFetch<T>(method: string, params: Record<string, unknown> = {}, deps: unknown[] = [], enabled = true) {
  const [data, setData] = useState<T | null>(null);
  const [loading, setLoading] = useState(false);
  const [tick, setTick] = useState(0);
  const key = JSON.stringify(params);
  useEffect(() => {
    if (!enabled) return;
    let alive = true;
    setLoading(true);
    call<T>(method, JSON.parse(key))
      .then((d) => alive && setData(d))
      .catch((e) => alive && toast.error(errorMessage(e)))
      .finally(() => alive && setLoading(false));
    return () => {
      alive = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [method, key, tick, enabled, ...deps]);
  return { data, loading, reload: () => setTick((t) => t + 1), setData };
}
