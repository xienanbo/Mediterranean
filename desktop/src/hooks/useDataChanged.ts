import { useEffect, useRef } from "react";
import { onDataChanged, type DataChangedEvent } from "../lib/scheduler";
import { onResourcesChanged } from "../lib/resourceEvents";

/** Subscribe to backend `data://changed` events for the given domains. */
export function useDataChanged(
  domains: string[] | "*",
  handler: (event: DataChangedEvent) => void,
): void {
  const handlerRef = useRef(handler);
  handlerRef.current = handler;
  const domainKey = domains === "*" ? "*" : domains.join(",");
  useEffect(() => {
    return onDataChanged(domainKey === "*" ? "*" : domainKey.split(","), (event) =>
      handlerRef.current(event),
    );
  }, [domainKey]);
}

/** Subscribe to local resource CRUD / import changes. */
export function useResourceChanged(handler: () => void, enabled = true): void {
  const handlerRef = useRef(handler);
  handlerRef.current = handler;
  useEffect(() => {
    if (!enabled) return;
    return onResourcesChanged(() => handlerRef.current());
  }, [enabled]);
}
