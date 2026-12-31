import { useCallback, useEffect, useRef, useState } from "react";
import { toErrorMessage } from "../api/errors";
import { useDataChanged, useResourceChanged } from "./useDataChanged";

interface AsyncDataOptions<T> {
  /** Initial value before the first load resolves. */
  initial?: T;
  /** Backend data domains that should trigger a reload. */
  domains?: string[] | "*";
  /** Reload when local resource CRUD changes happen. */
  resources?: boolean;
}

interface AsyncDataResult<T> {
  data: T | undefined;
  loading: boolean;
  error: string | null;
  reload: () => Promise<void>;
  setData: React.Dispatch<React.SetStateAction<T | undefined>>;
}

/**
 * Load data from the backend cache, keep loading/error state and reload on
 * scheduler data events or local resource changes. The loader always calls the
 * latest closure; `deps` control when an initial reload happens.
 */
export function useAsyncData<T>(
  loader: () => Promise<T>,
  deps: React.DependencyList,
  options: AsyncDataOptions<T> = {},
): AsyncDataResult<T> {
  const { initial, domains, resources = false } = options;
  const [data, setData] = useState<T | undefined>(initial);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const loaderRef = useRef(loader);
  loaderRef.current = loader;
  const mountedRef = useRef(true);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const reload = useCallback(async () => {
    setLoading(true);
    try {
      const value = await loaderRef.current();
      if (!mountedRef.current) return;
      setData(value);
      setError(null);
    } catch (err) {
      if (!mountedRef.current) return;
      setError(toErrorMessage(err));
    } finally {
      if (mountedRef.current) setLoading(false);
    }
  }, []);

  useEffect(() => {
    void reload();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, deps);

  useDataChanged(domains ?? [], () => {
    void reload();
  });
  useResourceChanged(() => {
    void reload();
  }, resources);

  return { data, loading, error, reload, setData };
}
