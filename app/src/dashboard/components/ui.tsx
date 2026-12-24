import { createContext, useCallback, useContext, useMemo, useRef, useState } from "react";
import type { ButtonHTMLAttributes, ComponentProps, HTMLAttributes, ReactNode, SelectHTMLAttributes } from "react";
import type { Chord } from "@/lib/bindings";
import { keyLabel } from "@/lib/format";

const cx = (...names: (string | false | undefined)[]) => names.filter(Boolean).join(" ");

/** One `main` button per screen; the rest stay plain. For links that look like buttons, use `className="btn"`. */
export function Button({ variant, big, className, ...rest }: ButtonHTMLAttributes<HTMLButtonElement> & { variant?: "main" | "danger"; big?: boolean }) {
  return <button type="button" className={cx("btn", variant, big && "big", className)} {...rest} />;
}

/** A quiet action written as a word, for rows and secondary choices. */
export function Action({ strong, className, ...rest }: ButtonHTMLAttributes<HTMLButtonElement> & { strong?: boolean }) {
  return <button type="button" className={cx("act", strong && "strong", className)} {...rest} />;
}

/** The VoiceFlow wordmark from public/. Two files because the mark's text colour flips with the theme. */
export function Logo() {
  return (
    <>
      <img src="/light-logo.png" alt="VoiceFlow" className="h-5 w-auto dark:hidden" />
      <img src="/dark-logo.png" alt="VoiceFlow" className="hidden h-5 w-auto dark:block" />
    </>
  );
}

export function Switch({ checked, onChange, label }: { checked: boolean; onChange: (v: boolean) => void; label: string }) {
  return <input type="checkbox" role="switch" aria-label={label} checked={checked} onChange={(e) => onChange(e.target.checked)} className="sw" />;
}

export function Select({ className, ...rest }: SelectHTMLAttributes<HTMLSelectElement>) {
  return <select className={cx("in", className)} {...rest} />;
}

export function Input({ className, ...rest }: ComponentProps<"input">) {
  return <input className={cx("in", className)} {...rest} />;
}

export function TextArea({ className, ...rest }: ComponentProps<"textarea">) {
  return <textarea className={cx("in", className)} {...rest} />;
}

/** A control with its name above it. */
export function Field({ label, className, children }: { label: string; className?: string; children: ReactNode }) {
  return (
    <label className={cx("field", className)}>
      <span>{label}</span>
      {children}
    </label>
  );
}

/** One setting: its name and help on the left, the control on the right, and what the control opens `below` both. */
export function Option({ label, help, below, children, ...rest }: { label: string; help?: ReactNode; below?: ReactNode; children?: ReactNode } & HTMLAttributes<HTMLDivElement>) {
  return (
    <div className="opt" {...rest}>
      <div className="min-w-0">
        <p>{label}</p>
        {help && <p className="help">{help}</p>}
      </div>
      <div className="ctl">{children}</div>
      {below && <div className="wide">{below}</div>}
    </div>
  );
}

export function Keys({ chord }: { chord: Chord | null | undefined }) {
  if (!chord?.length) return <span className="soft">Not set</span>;
  return (
    <span className="inline-flex flex-wrap gap-1">
      {chord.map((k) => (
        <kbd key={keyLabel(k)}>{keyLabel(k)}</kbd>
      ))}
    </span>
  );
}

export function Progress({ value, label }: { value: number; label: string }) {
  return (
    <div role="progressbar" aria-label={label} aria-valuenow={value} aria-valuemin={0} aria-valuemax={100} className="bar">
      <i style={{ width: `${value}%` }} />
    </div>
  );
}

export function Tabs<T extends string>({ value, onChange, tabs, label }: { value: T; onChange: (v: T) => void; tabs: { id: T; label: string; count?: number }[]; label: string }) {
  return (
    <div role="tablist" aria-label={label} className="tabs">
      {tabs.map((t) => (
        <button key={t.id} type="button" role="tab" aria-selected={value === t.id} onClick={() => onChange(t.id)}>
          {t.label}
          {t.count !== undefined && <span className="small soft num"> {t.count}</span>}
        </button>
      ))}
    </div>
  );
}

export function Empty({ title, children }: { title: string; children?: ReactNode }) {
  return (
    <div className="empty">
      <p className="take-text">{title}</p>
      {children && <div>{children}</div>}
    </div>
  );
}

type Toast = { id: number; message: ReactNode; action?: { label: string; run: () => void }; tone: "default" | "error" };
type ToastApi = { push: (message: ReactNode, opts?: { action?: Toast["action"]; tone?: Toast["tone"]; ms?: number }) => void };

const ToastContext = createContext<ToastApi>({ push: () => {} });

export function useToast(): ToastApi {
  return useContext(ToastContext);
}

export function ToastProvider({ children }: { children: ReactNode }) {
  const [toasts, setToasts] = useState<Toast[]>([]);
  const seq = useRef(0);
  const dismiss = useCallback((id: number) => setToasts((t) => t.filter((x) => x.id !== id)), []);
  const push = useCallback<ToastApi["push"]>(
    (message, opts = {}) => {
      const id = ++seq.current;
      setToasts((t) => [...t.slice(-3), { id, message, action: opts.action, tone: opts.tone ?? "default" }]);
      setTimeout(() => dismiss(id), opts.ms ?? 6000);
    },
    [dismiss],
  );
  const api = useMemo(() => ({ push }), [push]);
  return (
    <ToastContext.Provider value={api}>
      {children}
      <div aria-live="polite" className="toasts">
        {toasts.map((t) => (
          <div key={t.id} role={t.tone === "error" ? "alert" : "status"} className={cx("toast", t.tone === "error" && "bad")}>
            <div className="min-w-0">{t.message}</div>
            {t.action && (
              <button
                type="button"
                onClick={() => {
                  t.action!.run();
                  dismiss(t.id);
                }}
              >
                {t.action.label}
              </button>
            )}
            <button type="button" className="small" onClick={() => dismiss(t.id)}>
              Close
            </button>
          </div>
        ))}
      </div>
    </ToastContext.Provider>
  );
}
