import { createContext, useCallback, useContext, useMemo, useRef, useState } from "react";
import type { ButtonHTMLAttributes, ReactNode, SelectHTMLAttributes, InputHTMLAttributes } from "react";
import { X } from "lucide-react";

type Variant = "primary" | "ghost" | "outline" | "danger";

const variants: Record<Variant, string> = {
  primary: "bg-accent text-black hover:bg-accent-soft",
  ghost: "text-muted hover:text-fg hover:bg-secondary",
  outline: "border border-line text-fg hover:bg-secondary",
  danger: "border border-line text-danger hover:bg-danger/10",
};

export function Button({ variant = "outline", size = "md", className = "", ...rest }: ButtonHTMLAttributes<HTMLButtonElement> & { variant?: Variant; size?: "sm" | "md" | "lg" }) {
  const sizes = { sm: "h-7 px-2.5 text-xs gap-1.5", md: "h-9 px-3.5 text-sm gap-2", lg: "h-12 px-6 text-base gap-2.5" };
  return (
    <button
      type="button"
      className={`inline-flex items-center justify-center rounded-md font-medium transition-colors duration-150 disabled:opacity-40 disabled:pointer-events-none focus-visible:outline-2 focus-visible:outline-accent-ink ${sizes[size]} ${variants[variant]} ${className}`}
      {...rest}
    />
  );
}

export function IconButton({ label, className = "", ...rest }: ButtonHTMLAttributes<HTMLButtonElement> & { label: string }) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      className={`inline-flex h-8 w-8 items-center justify-center rounded-md text-muted transition-colors hover:bg-secondary hover:text-fg focus-visible:outline-2 focus-visible:outline-accent-ink ${className}`}
      {...rest}
    />
  );
}

/** The VoiceFlow wordmark from public/. Two files because the mark's text colour flips with the theme. */
export function Logo({ className = "h-5" }: { className?: string }) {
  return (
    <>
      <img src="/light-logo.png" alt="VoiceFlow" className={`w-auto dark:hidden ${className}`} />
      <img src="/dark-logo.png" alt="VoiceFlow" className={`hidden w-auto dark:block ${className}`} />
    </>
  );
}

export function Panel({ className = "", children }: { className?: string; children: ReactNode }) {
  return <section className={`panel ${className}`}>{children}</section>;
}

export function PageHeader({ title, lead, actions }: { title: string; lead?: string; actions?: ReactNode }) {
  return (
    <header className="mb-10 flex flex-wrap items-end justify-between gap-6">
      <div className="min-w-0">
        <h1 className="font-display text-4xl leading-[1.05] font-medium md:text-[44px]">{title}</h1>
        {lead && <p className="mt-3 max-w-2xl text-[15px] text-muted">{lead}</p>}
      </div>
      {actions && <div className="flex items-center gap-2">{actions}</div>}
    </header>
  );
}

export function Switch({ checked, onChange, label, disabled }: { checked: boolean; onChange: (v: boolean) => void; label: string; disabled?: boolean }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={`relative inline-flex h-5 w-9 shrink-0 items-center rounded-full transition-colors duration-200 focus-visible:outline-2 focus-visible:outline-accent-ink disabled:opacity-40 ${checked ? "bg-accent" : "bg-fg/15"}`}
    >
      <span className={`inline-block h-4 w-4 rounded-full bg-white shadow transition-transform duration-200 ${checked ? "translate-x-[18px]" : "translate-x-0.5"}`} />
    </button>
  );
}

const field = "h-9 rounded-md border border-line bg-surface px-3 text-sm text-fg outline-none transition-colors focus:border-accent";

export function Select({ className = "", ...rest }: SelectHTMLAttributes<HTMLSelectElement>) {
  return <select className={`${field} pr-8 ${className}`} {...rest} />;
}

export function Input({ className = "", ...rest }: InputHTMLAttributes<HTMLInputElement>) {
  return <input className={`${field} ${className}`} {...rest} />;
}

export function Badge({ tone = "accent", children }: { tone?: "accent" | "muted" | "warn" | "danger"; children: ReactNode }) {
  const cls = tone === "accent" ? "badge" : `badge badge-${tone}`;
  return <span className={cls}>{children}</span>;
}

export function Progress({ value, label }: { value: number; label: string }) {
  return (
    <div role="progressbar" aria-label={label} aria-valuenow={value} aria-valuemin={0} aria-valuemax={100} className="h-1.5 w-full overflow-hidden rounded-full bg-fg/10">
      <div className="h-full rounded-full bg-accent transition-[width] duration-200" style={{ width: `${value}%` }} />
    </div>
  );
}

export function Tabs<T extends string>({ value, onChange, tabs }: { value: T; onChange: (v: T) => void; tabs: { id: T; label: string; count?: number }[] }) {
  return (
    <div role="tablist" className="inline-flex gap-1 rounded-lg border border-line bg-surface p-1">
      {tabs.map((t) => (
        <button
          key={t.id}
          type="button"
          role="tab"
          aria-selected={value === t.id}
          onClick={() => onChange(t.id)}
          className={`flex h-8 items-center gap-2 rounded-md px-3 text-sm transition-colors ${value === t.id ? "bg-secondary text-fg" : "text-muted hover:text-fg"}`}
        >
          {t.label}
          {t.count !== undefined && <span className="font-mono text-xs text-muted">{t.count}</span>}
        </button>
      ))}
    </div>
  );
}

export function Empty({ title, children }: { title: string; children?: ReactNode }) {
  return (
    <div className="panel flex flex-col items-center justify-center gap-2 px-6 py-14 text-center">
      <p className="text-base font-medium">{title}</p>
      {children && <div className="max-w-md text-sm text-muted">{children}</div>}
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
      <div aria-live="polite" className="pointer-events-none fixed right-5 bottom-5 z-50 flex w-[380px] max-w-[calc(100vw-2.5rem)] flex-col gap-2">
        {toasts.map((t) => (
          <div
            key={t.id}
            role="status"
            className={`enter pointer-events-auto flex items-start gap-3 rounded-lg border bg-elevated px-4 py-3 text-sm shadow-lg shadow-black/20 ${t.tone === "error" ? "border-danger/40" : "border-line"}`}
          >
            <div className="min-w-0 flex-1 pt-0.5">{t.message}</div>
            {t.action && (
              <button
                type="button"
                className="shrink-0 pt-0.5 font-medium text-accent-ink hover:underline"
                onClick={() => {
                  t.action!.run();
                  dismiss(t.id);
                }}
              >
                {t.action.label}
              </button>
            )}
            <button type="button" aria-label="Dismiss" className="shrink-0 pt-0.5 text-muted hover:text-fg" onClick={() => dismiss(t.id)}>
              <X size={14} />
            </button>
          </div>
        ))}
      </div>
    </ToastContext.Provider>
  );
}
