import { createContext, useCallback, useContext, useRef, useState, type ReactNode } from "react";
import { Modal } from "../Sidebar";
import { btnCls, btnGhostCls } from "../lib/ui";

export interface ConfirmOptions {
  title: string;
  message: string;
  confirmLabel?: string;
  cancelLabel?: string;
  danger?: boolean;
}

type ConfirmFn = (options: ConfirmOptions) => Promise<boolean>;

const ConfirmContext = createContext<ConfirmFn>(() => Promise.resolve(false));

interface PendingConfirm {
  options: ConfirmOptions;
  resolve: (value: boolean) => void;
}

/** Global replacement for `window.confirm` using the app's Modal style. */
export function ConfirmProvider({ children }: { children: ReactNode }) {
  const [pending, setPending] = useState<PendingConfirm | null>(null);
  const pendingRef = useRef<PendingConfirm | null>(null);
  pendingRef.current = pending;

  const confirm = useCallback<ConfirmFn>((options) => {
    return new Promise<boolean>((resolve) => {
      const earlier = pendingRef.current;
      if (earlier) earlier.resolve(false);
      setPending({ options, resolve });
    });
  }, []);

  const finish = (value: boolean) => {
    pending?.resolve(value);
    setPending(null);
  };

  return (
    <ConfirmContext.Provider value={confirm}>
      {children}
      {pending && (
        <Modal title={pending.options.title} onClose={() => finish(false)} widthClass="max-w-md">
          <div className="space-y-4 text-sm">
            <div className="whitespace-pre-wrap text-slate-300">{pending.options.message}</div>
            <div className="flex justify-end gap-2">
              <button type="button" className={btnGhostCls} onClick={() => finish(false)}>
                {pending.options.cancelLabel ?? "取消"}
              </button>
              <button
                type="button"
                autoFocus
                className={
                  pending.options.danger
                    ? "rounded bg-rose-600 px-2.5 py-1 text-xs text-white hover:bg-rose-500"
                    : btnCls
                }
                onClick={() => finish(true)}
              >
                {pending.options.confirmLabel ?? "确定"}
              </button>
            </div>
          </div>
        </Modal>
      )}
    </ConfirmContext.Provider>
  );
}

export function useConfirm(): ConfirmFn {
  return useContext(ConfirmContext);
}
