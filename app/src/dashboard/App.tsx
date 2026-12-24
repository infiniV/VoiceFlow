import { useEffect, useLayoutEffect, useRef } from "react";
import { HashRouter, Link, NavLink, Navigate, Outlet, Route, Routes, useLocation, useNavigate } from "react-router";
import { commands } from "@/lib/bindings";
import type { ModelRow_Serialize } from "@/lib/bindings";
import { Logo, ToastProvider } from "@/dashboard/components/ui";
import { SettingsProvider, useSettings } from "@/dashboard/settings";
import { useLoad } from "@/dashboard/hooks";
import { DictationPage } from "@/dashboard/routes/Dictation";
import { DictionaryPage } from "@/dashboard/routes/Dictionary";
import { MeetingsListPage } from "@/dashboard/routes/meetings/MeetingsList";
import { MeetingRecorderPage } from "@/dashboard/routes/meetings/MeetingRecorder";
import { MeetingDetailPage } from "@/dashboard/routes/meetings/MeetingDetail";
import { SettingsPage } from "@/dashboard/routes/Settings";
import { NEEDS_MODEL, SpeechModelPage } from "@/dashboard/routes/SpeechModel";
import { ThisComputerPage } from "@/dashboard/routes/ThisComputer";
import { OnboardingPage } from "@/dashboard/routes/Onboarding";
import { Light } from "@/dashboard/components/Light";

const nav = [
  { to: "/", label: "Dictation", end: true },
  { to: "/meetings", label: "Meetings" },
  { to: "/words", label: "Words" },
  { to: "/settings", label: "Settings" },
];

/** Addresses the app has used before. The fix key opens /fix from Rust. */
const moved = { fix: "/?fix", dictionary: "/words", models: "/settings/model", system: "/settings/computer" };

/** True when dictation cannot work: the selected speech model is neither ready nor on its way. */
function needsModel(rows: ModelRow_Serialize[], selected: string): boolean {
  const row = rows.find((r) => r.spec.id === selected);
  if (!row) return true;
  return row.status === "Missing" || (typeof row.status === "object" && "Failed" in row.status);
}

function Shell() {
  const { settings } = useSettings();
  const navigate = useNavigate();
  const location = useLocation();
  const models = useLoad(() => commands.listModels());
  const modelChecked = useRef(false);
  useLayoutEffect(() => {
    document.documentElement.scrollTop = 0;
  }, [location.pathname]);
  useEffect(() => {
    if (!settings) return;
    if (!settings.general.onboarding_done) {
      navigate("/onboarding", { replace: true });
      return;
    }
    // An upgrade (or a deleted file) can leave a user who is set up without a usable model. That needs a download, not
    // setup again. Once per launch, so deleting a model in Settings doesn't bounce the user away.
    if (!models.data || modelChecked.current) return;
    modelChecked.current = true;
    if (needsModel(models.data, settings.stt.model)) navigate("/settings/model", { replace: true, state: NEEDS_MODEL });
  }, [settings, models.data, location.pathname, navigate]);
  return (
    <div className="shell">
      <div className="sky">
        {location.pathname === "/words" && <Light scene="words" />}
        {location.pathname.startsWith("/settings") && <Light scene="settings" />}
      </div>
      <header className="top">
        <Link to="/" className="shrink-0">
          <Logo />
        </Link>
        <nav aria-label="Main">
          {nav.map(({ to, label, end }) => (
            <NavLink key={to} to={to} end={end}>
              {label}
            </NavLink>
          ))}
        </nav>
      </header>
      <main className="page">
        <Outlet />
      </main>
    </div>
  );
}

export function AppRoutes() {
  return (
    <Routes>
      <Route path="/onboarding" element={<OnboardingPage />} />
      <Route element={<Shell />}>
        <Route index element={<DictationPage />} />
        <Route path="words" element={<DictionaryPage />} />
        <Route path="meetings" element={<MeetingsListPage />} />
        <Route path="meetings/record" element={<MeetingRecorderPage />} />
        <Route path="meetings/:id" element={<MeetingDetailPage />} />
        <Route path="settings" element={<SettingsPage />} />
        <Route path="settings/model" element={<SpeechModelPage />} />
        <Route path="settings/computer" element={<ThisComputerPage />} />
        {Object.entries(moved).map(([from, to]) => (
          <Route key={from} path={from} element={<Navigate to={to} replace />} />
        ))}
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
