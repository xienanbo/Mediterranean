/**
 * Lightweight in-process event bus for local resource CRUD changes.
 *
 * Resource updates in the workspace (add/edit/delete/test/import) notify
 * mounted views so they can reload cached data in place instead of relying on
 * React key remounts.
 */

type Listener = () => void;

const listeners = new Set<Listener>();

export function notifyResourcesChanged(): void {
  for (const listener of [...listeners]) {
    try {
      listener();
    } catch (err) {
      console.error("resource change listener failed", err);
    }
  }
}

export function onResourcesChanged(listener: Listener): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}
