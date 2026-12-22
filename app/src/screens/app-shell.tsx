// Rahmen der App: Kopf, Reiter, Bereiche, Einstellungen und Rückfragen.
import { Settings, TriangleAlert, X } from "lucide-react";
import { useEffect } from "react";

import { useAppStore, type Tab } from "../store/app-store";
import { useChatStore } from "../store/chat-store";
import { useFriendStore } from "../store/friend-store";
import { useHostStore } from "../store/host-store";
import { useUpdateStore } from "../store/update-store";
import { BrandMark } from "../ui/brand-mark";
import { Button } from "../ui/button";
import { Icon } from "../ui/icon";
import { Appear } from "../ui/motion/appear";
import { Notice } from "../ui/notice";
import { panelId, tabId, Tabs } from "../ui/tabs";
import { ChatDialog, UnreadChat } from "./chat";
import { ConfirmHost } from "./confirm-host";
import { HostScreen } from "./host-screen";
import { JoinScreen } from "./join-screen";
import { WebInvitation } from "./join-web";
import { SettingsDialog } from "./settings-dialog";
import { UpdateNotice } from "./update-notice";

const TABS: { value: Tab; label: string }[] = [
  { value: "host", label: "Hosten" },
  { value: "join", label: "Mitspielen" },
];

export function AppShell() {
  const status = useAppStore((s) => s.status);
  const startError = useAppStore((s) => s.info?.start_error ?? null);
  const appError = useAppStore((s) => s.error);
  const tab = useAppStore((s) => s.tab);
  const setTab = useAppStore((s) => s.setTab);
  const setSettingsOpen = useAppStore((s) => s.setSettingsOpen);
  const startApp = useAppStore((s) => s.start);
  const startChat = useChatStore((s) => s.start);
  const dismissAppError = useAppStore((s) => s.dismissError);
  const startHost = useHostStore((s) => s.start);
  const hostError = useHostStore((s) => s.error);
  const dismissHostError = useHostStore((s) => s.dismissError);
  const startFriend = useFriendStore((s) => s.start);
  const friendError = useFriendStore((s) => s.error);
  const dismissFriendError = useFriendStore((s) => s.dismissError);
  const startUpdates = useUpdateStore((s) => s.start);

  useEffect(() => {
    void startApp().then((ok) => {
      if (!ok) return;
      void startUpdates();
      void startChat();
      void Promise.all([startHost(), startFriend(useAppStore.getState().info?.id)]).then(() => {
        if (useHostStore.getState().status?.enabled === false) useAppStore.getState().preferJoining();
      });
    });
  }, [startApp, startHost, startFriend, startUpdates, startChat]);

  if (status === "loading") return null;
  if (status === "failed" || startError) {
    return <StartError reason={startError ?? appError ?? "Unbekannter Fehler."} />;
  }

  const error = appError ?? hostError ?? friendError;
  const dismiss = appError ? dismissAppError : hostError ? dismissHostError : dismissFriendError;

  return (
    <div className="flex h-full flex-col">
      <header className="flex h-14 shrink-0 items-center justify-between pr-2 pl-4">
        <div className="flex items-center gap-2">
          <BrandMark />
          <h1 className="text-xl font-semibold">GameTunnel</h1>
        </div>
        <div className="flex min-w-0 items-center gap-1 pl-2">
          <UnreadChat />
          <Button variant="ghost" size="icon" aria-label="Einstellungen" onClick={() => setSettingsOpen(true)}>
            <Icon icon={Settings} />
          </Button>
        </div>
      </header>
      <div className="px-4 pb-3">
        <Tabs label="Bereich" items={TABS} value={tab} onChange={setTab} />
      </div>
      <div className="px-4">
        <UpdateNotice />
        <Appear show={error !== null}>
          <div className="pb-3">
            <Notice
              tone="danger"
              icon={TriangleAlert}
              action={
                <Button variant="ghost" size="icon" aria-label="Meldung schließen" onClick={dismiss} className="-my-2 -mr-2">
                  <Icon icon={X} />
                </Button>
              }
            >
              {error}
            </Notice>
          </div>
        </Appear>
      </div>
      <main
        key={tab}
        id={panelId(tab)}
        role="tabpanel"
        tabIndex={0}
        aria-labelledby={tabId(tab)}
        className="flex-1 overflow-y-auto px-4 pb-6"
      >
        {tab === "host" ? <HostScreen /> : <JoinScreen />}
      </main>
      <SettingsDialog />
      <ChatDialog />
      <WebInvitation />
      <ConfirmHost />
    </div>
  );
}

function StartError({ reason }: { reason: string }) {
  return (
    <div className="flex h-full flex-col items-center justify-center gap-3 p-8 text-center">
      <BrandMark size={40} />
      <h1 className="text-xl font-semibold">GameTunnel startet nicht</h1>
      <p className="text-sm text-muted">{reason}</p>
      <p className="text-xs text-muted">Läuft GameTunnel schon in der Kommandozeile? Dort beenden und die App neu öffnen.</p>
    </div>
  );
}
