import { useEffect } from "react";
import { HashRouter, NavLink, Navigate, Outlet, Route, Routes, useLocation, useNavigate } from "react-router";
import { AudioLines, BookA, Boxes, Home, Settings as SettingsIcon, Stethoscope } from "lucide-react";
import { events } from "@/lib/bindings";
import { chordLabel } from "@/lib/format";
import { Logo, ToastProvider, useToast } from "@/dashboard/components/ui";
import { SettingsProvider, useSettings } from "@/dashboard/settings";
import { useEvent } from "@/dashboard/hooks";
import { HomePage } from "@/dashboard/routes/Home";
import { DictionaryPage } from "@/dashboard/routes/Dictionary";
import { MeetingsListPage } from "@/dashboard/routes/meetings/MeetingsList";
import { MeetingRecorderPage } from "@/dashboard/routes/meetings/MeetingRecorder";
import { MeetingDetailPage } from "@/dashboard/routes/meetings/MeetingDetail";
import { ModelsPage } from "@/dashboard/routes/Models";
import { SettingsPage } from "@/dashboard/routes/Settings";
import { SystemPage } from "@/dashboard/routes/System";
import { OnboardingPage } from "@/dashboard/routes/Onboarding";
import { FixLastPage } from "@/dashboard/routes/FixLast";
import { LearnedToast } from "@/dashboard/components/LearnedToast";

const nav = [
  { to: "/", label: "Home", icon: Home, end: true },
  { to: "/dictionary", label: "Dictionary", icon: BookA },
  { to: "/meetings", label: "Meetings", icon: AudioLines },
  { to: "/models", label: "Models", icon: Boxes },
  { to: "/settings", label: "Settings", icon: SettingsIcon },
  { to: "/system", label: "System check", icon: Stethoscope },
];

function Shell() {
  const { settings } = useSettings();
  const toast = useToast();
  const navigate = useNavigate();
  const location = useLocation();
  useEvent(events.learnedEvent, (entry) => toast.push(<LearnedToast entries={[entry]} />));
  useEffect(() => {
    if (settings && !settings.general.onboarding_done && location.pathname !== "/onboarding") navigate("/onboarding", { replace: true });
  }, [settings, location.pathname, navigate]);
  return (
    <div className="flex h-full">
      <aside className="flex w-60 shrink-0 flex-col border-r border-line bg-surface/60 px-3 py-6">
        <div className="mb-8 px-3">
          <Logo className="h-[18px]" />
        </div>
        <nav aria-label="Main" className="flex flex-col gap-0.5">
          {nav.map(({ to, label, icon: Icon, end }) => (
            <NavLink
              key={to}
              to={to}
              end={end}
              className={({ isActive }) =>
                `flex h-9 items-center gap-3 rounded-md px-3 text-sm transition-colors focus-visible:outline-2 focus-visible:outline-accent-ink ${isActive ? "bg-secondary font-medium text-fg" : "text-muted hover:bg-secondary/60 hover:text-fg"}`
              }
            >
              <Icon size={16} strokeWidth={1.75} />
              {label}
            </NavLink>
          ))}
        </nav>
        <div className="mt-auto space-y-3 px-3 text-xs text-muted">
          <p className="leading-relaxed">
            Hold <kbd className="rounded border border-line bg-bg px-1 py-0.5 font-mono text-[11px] text-fg">{chordLabel(settings?.hotkeys.hold)}</kbd> in any app to dictate.
          </p>
          <p>v2.0.0, runs on this machine</p>
        </div>
      </aside>
      <main className="min-w-0 flex-1 overflow-y-auto">
        <div className="mx-auto max-w-5xl px-10 py-12">
          <Outlet />
        </div>
      </main>
    </div>
  );
}

export function AppRoutes() {
  return (
    <Routes>
      <Route path="/onboarding" element={<OnboardingPage />} />
      <Route path="/fix" element={<FixLastPage />} />
      <Route element={<Shell />}>
        <Route index element={<HomePage />} />
        <Route path="dictionary" element={<DictionaryPage />} />
        <Route path="meetings" element={<MeetingsListPage />} />
        <Route path="meetings/record" element={<MeetingRecorderPage />} />
        <Route path="meetings/:id" element={<MeetingDetailPage />} />
        <Route path="models" element={<ModelsPage />} />
        <Route path="settings" element={<SettingsPage />} />
        <Route path="system" element={<SystemPage />} />
        <Route path="*" element={<Navigate to="/" replace />} />
      </Route>
    </Routes>
  );
}

export function Providers({ children }: { children: React.ReactNode }) {
  return (
    <ToastProvider>
      <SettingsProvider>{children}</SettingsProvider>
    </ToastProvider>
  );
}

export function App() {
  return (
    <Providers>
      <HashRouter>
        <AppRoutes />
      </HashRouter>
    </Providers>
  );
}
