import { useEffect, useLayoutEffect, useRef } from "react";
import { HashRouter, Link, NavLink, Navigate, Outlet, Route, Routes, useLocation, useNavigate } from "react-router";
import { commands, events } from "@/lib/bindings";
import type { MeetingEvent, ModelRow_Serialize } from "@/lib/bindings";
import { Logo, ToastProvider, useToast } from "@/dashboard/components/ui";
import { SettingsProvider, useSettings } from "@/dashboard/settings";
import { useEvent, useLoad } from "@/dashboard/hooks";
import { DictationPage } from "@/dashboard/routes/Dictation";
import { WordsPage } from "@/dashboard/routes/Words";
import { MeetingsListPage } from "@/dashboard/routes/meetings/MeetingsList";
import { MeetingRecorderPage } from "@/dashboard/routes/meetings/MeetingRecorder";
import { MeetingDetailPage } from "@/dashboard/routes/meetings/MeetingDetail";
import { stopped } from "@/dashboard/routes/meetings/news";
import { SettingsPage } from "@/dashboard/routes/Settings";
import { NEEDS_MODEL, SpeechModelPage } from "@/dashboard/routes/SpeechModel";
import { CRASHED, ThisComputerPage } from "@/dashboard/routes/ThisComputer";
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
  const toast = useToast();
  const told = useRef<MeetingEvent | null>(null);
  // The recorder page says this itself. It stays up for hours, because the window can be hidden during a call.
  useEvent(events.meetingEvent, (e) => {
    const over = stopped(e);
    if (!over) return;
    // It comes twice, at once and when the recording is saved. The second is news only if nothing could be kept.
    const before = told.current;
    told.current = e;
    if (before?.id === e.id && (stopped(before)?.kept === over.kept || e.elapsed_ms >= 1000)) return;
    if (location.pathname !== "/meetings/record") {
      toast.push(`${over.says} ${over.kept}`, { tone: "error", ms: 12 * 3_600_000, action: { label: "Open it", run: () => navigate(`/meetings/${e.id}`) } });
    }
  });
  useLayoutEffect(() => {
    document.documentElement.scrollTop = 0;
  }, [location.pathname]);
  useEffect(() => {
    if (!settings) return;
    // The report of a crash during setup can be read without finishing setup.
    if (!settings.general.onboarding_done && location.pathname === "/settings/computer") return;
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
    <>
      <CrashNotice />
      <UpdateNotice />
      <Routes>
        <Route path="/onboarding" element={<OnboardingPage />} />
        <Route element={<Shell />}>
          <Route index element={<DictationPage />} />
          <Route path="words" element={<WordsPage />} />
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
    </>
  );
}

/** After a crash, the next start says so and offers the report. It stays up until it is dismissed. */
function CrashNotice() {
  const toast = useToast();
  const navigate = useNavigate();
  const { data } = useLoad(() => commands.crashedBefore());
  const go = useRef(navigate);
  useEffect(() => {
    go.current = navigate;
  });
  useEffect(() => {
    if (!data) return;
    const see = () => void go.current("/settings/computer", { state: CRASHED });
    toast.push("VoiceFlow stopped by accident the last time. There is a report you can read and save.", { ms: 12 * 3_600_000, action: { label: "See the report", run: see } });
  }, [data, toast]);
  return null;
}

/** A copy from a package can't replace itself, so it says once per start and version that there is a new one. The
 *  others install quietly and Settings has the news. */
function UpdateNotice() {
  const toast = useToast();
  const { data, setData } = useLoad(() => commands.updates());
  useEvent(events.updateEvent, setData);
  const told = useRef("");
  useEffect(() => {
    const found = typeof data?.state === "object" && "Available" in data.state ? data.state.Available : null;
    if (!found || told.current === found.version) return;
    told.current = found.version;
    const says = (
      <>
        VoiceFlow {found.version} is available.{" "}
        <a href={found.link} target="_blank" rel="noreferrer">
          Get it here
        </a>
      </>
    );
    toast.push(says, { ms: 12 * 3_600_000 });
  }, [data, toast]);
  return null;
}

/** What happened to the user's files at this start. It stays up, also over setup, until it is dismissed. */
function Notices() {
  const toast = useToast();
  const { data } = useLoad(() => commands.notices());
  useEffect(() => {
    for (const says of data ?? []) toast.push(says, { ms: 12 * 3_600_000 });
  }, [data, toast]);
  return null;
}

export function Providers({ children }: { children: React.ReactNode }) {
  return (
    <ToastProvider>
      <Notices />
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
