// Eine Verbindung im Vordergrund. Alle Freunde bleiben im Hintergrund verbunden.
import { ChevronDown, MailOpen } from "lucide-react";

import type { HostView } from "../requests/friend";
import { useDisplayStore } from "../store/display-store";
import { selectedHost, useFriendStore } from "../store/friend-store";
import { useHostStore } from "../store/host-store";
import { Button } from "../ui/button";
import { Icon } from "../ui/icon";
import { StatusDot } from "../ui/status-text";
import { AddHostDialog } from "./add-host-dialog";
import { ChatButton } from "./chat";
import { displayName, peerVersion, sessionStatus } from "./format";
import { Friends } from "./friends";
import { HostCard } from "./host-card";

function connectionLabel(host: HostView, name: string) {
  return host.state.kind === "online" ? `Mit ${name} verbunden` : `${name} · ${sessionStatus(host.state).label}`;
}

function Connection({ host, hosts }: { host: HostView; hosts: HostView[] }) {
  const selectHost = useFriendStore((s) => s.selectHost);
  const showPeerVersions = useDisplayStore((s) => s.enabled);
  const version = peerVersion({ guest: null, host }, showPeerVersions);
  return (
    <div className="relative flex min-w-0 items-center gap-2 rounded-sm py-2 has-focus-visible:outline-2">
      <StatusDot tone={sessionStatus(host.state).tone} />
      <h2 className="min-w-0" role="status">
        <span className="block truncate font-medium">{connectionLabel(host, displayName(host, hosts))}</span>
        {version && <span className="block text-xs wrap-anywhere text-muted">{version}</span>}
      </h2>
      {hosts.length > 1 && (
        <>
          <Icon icon={ChevronDown} size={16} className="shrink-0 text-muted" />
          <select
            className="absolute inset-0 w-full cursor-pointer opacity-0"
            aria-label="Freund wählen"
            value={host.id}
            onChange={(event) => selectHost(event.target.value)}
          >
            {hosts.map((item) => {
              const itemVersion = peerVersion({ guest: null, host: item }, showPeerVersions);
              return (
                <option key={item.id} value={item.id}>
                  {displayName(item, hosts)} · {sessionStatus(item.state).label}
                  {item.state.kind === "online" && item.web_invites.length > 0 && " · Einladung"}
                  {itemVersion && ` · ${itemVersion}`}
                </option>
              );
            })}
          </select>
        </>
      )}
    </div>
  );
}

export function JoinScreen() {
  const status = useFriendStore((s) => s.status);
  const hostId = useFriendStore((s) => s.hostId);
  const openAdd = useFriendStore((s) => s.openAdd);
  const guests = useHostStore((s) => !!s.status?.friends.length);
  if (!status) return null;
  const host = selectedHost(status.hosts, hostId);

  return (
    <div className="flex flex-col gap-2">
      {host ? (
        <>
          <div className="flex items-center justify-between gap-2 pl-1">
            <Connection host={host} hosts={status.hosts} />
            <div className="flex items-center">
              <ChatButton id={host.id} name={displayName(host, status.hosts)} />
              <Button variant="ghost" onClick={() => openAdd()} className="px-2" aria-label="Einladung öffnen">
                <Icon icon={MailOpen} size={16} />
                <span>
                  Einladung<span className="sr-only"> öffnen</span>
                </span>
              </Button>
            </div>
          </div>
          <HostCard key={host.id} host={host} name={displayName(host, status.hosts)} />
        </>
      ) : (
        <section className="flex flex-col gap-3 rounded-md border border-border bg-surface p-4">
          <h2 className="text-xl font-semibold">Du hast eine Einladung?</h2>
          <p className="text-sm text-muted">
            Kopiere die ganze Nachricht aus eurem Chat. Das Passwort bekommst du separat. Beim nächsten Mal verbindet sich GameTunnel
            automatisch.
          </p>
          <Button variant="action" onClick={() => openAdd()}>
            <Icon icon={MailOpen} />
            Einladung öffnen
          </Button>
        </section>
      )}
      {(host || guests) && <Friends />}
      <AddHostDialog />
    </div>
  );
}
