import { useEffect } from "react";
import { Spinner } from "./components/ui";
import { AppLayout } from "./layouts/AppLayout";
import { AiPage } from "./pages/AiPage";
import { ClipboardPage } from "./pages/ClipboardPage";
import { DevicesPage } from "./pages/DevicesPage";
import { DropPage } from "./pages/DropPage";
import { HistoryPage } from "./pages/HistoryPage";
import { HomePage } from "./pages/HomePage";
import { SettingsPage } from "./pages/SettingsPage";
import { SharesPage } from "./pages/SharesPage";
import { TransferPage } from "./pages/TransferPage";
import { isDesktopApp } from "./services/api";
import { startSync } from "./services/sync";
import { useStore } from "./store";
import type { PageId } from "./types";

const PAGES: Record<PageId, () => JSX.Element | null> = {
  home: HomePage,
  devices: DevicesPage,
  transfer: TransferPage,
  clipboard: ClipboardPage,
  drop: DropPage,
  ai: AiPage,
  shares: SharesPage,
  history: HistoryPage,
  settings: SettingsPage,
};

function NotDesktop() {
  return (
    <div className="flex h-full items-center justify-center p-8 text-center">
      <div className="max-w-md space-y-3">
        <h1 className="text-xl font-semibold">LOCAL OS needs its desktop shell</h1>
        <p className="text-ink-dim">
          This page is the interface only. Networking, file transfer and clipboard run in the Rust backend, which exists only inside
          the desktop app. Start it with <code className="rounded bg-raised px-1.5 py-0.5 font-mono text-xs">npm run tauri dev</code>.
        </p>
      </div>
    </div>
  );
}

export default function App() {
  const ready = useStore((s) => s.ready);
  const page = useStore((s) => s.page);
  const theme = useStore((s) => s.settings?.theme ?? "dark");
  const desktop = isDesktopApp();

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
  }, [theme]);

  useEffect(() => {
    if (!desktop) return;
    let stop: (() => void) | undefined;
    let cancelled = false;
    startSync()
      .then((fn) => {
        if (cancelled) fn();
        else stop = fn;
      })
      .catch((e) => console.error("startup failed", e));
    return () => {
      cancelled = true;
      stop?.();
    };
  }, [desktop]);

  if (!desktop) return <NotDesktop />;
  if (!ready) {
    return (
      <div className="flex h-full items-center justify-center">
        <Spinner label="Starting LOCAL OS…" />
      </div>
    );
  }
  const Page = PAGES[page];
  return (
    <AppLayout>
      <Page />
    </AppLayout>
  );
}
