// Reiter „Hosten“: an/aus, Passwort, Einladung, Server und Freunde.
import { Check, Copy, KeyRound, Plus, Radar, Trash2, TriangleAlert, UserMinus } from "lucide-react";

import { useAppStore } from "../store/app-store";
import { useConfirm } from "../store/confirm-store";
import { useHostStore } from "../store/host-store";
import { Button } from "../ui/button";
import { Code } from "../ui/code";
import { EmptyState } from "../ui/empty-state";
import { Icon } from "../ui/icon";
import { Item, ItemGroup } from "../ui/item";
import { Appear } from "../ui/motion/appear";
import { Swap } from "../ui/motion/swap";
import { Notice } from "../ui/notice";
import { Section } from "../ui/section";
import { StatusDot, StatusText } from "../ui/status-text";
import { Switch } from "../ui/switch";
import { AddServerDialog } from "./add-server-dialog";
import { formatPath, formatPorts, serverStatus, shortId } from "./format";
import { PasswordDialog } from "./password-dialog";

export function HostScreen() {
  const status = useHostStore((s) => s.status);
  const detected = useHostStore((s) => s.detected);
  const inviteCopied = useHostStore((s) => s.inviteCopied);
  const setEnabled = useHostStore((s) => s.setEnabled);
  const openDialog = useHostStore((s) => s.openDialog);
  const addServer = useHostStore((s) => s.addServer);
  const removeServer = useHostStore((s) => s.removeServer);
  const removeFriend = useHostStore((s) => s.removeFriend);
  const copyInvite = useHostStore((s) => s.copyInvite);
  const profiles = useAppStore((s) => s.profiles);
  const confirm = useConfirm();

  if (!status) return null;
  const detectedProfiles = profiles.filter((p) => detected.includes(p.id));

  async function askRemoveServer(id: string, name: string) {
    const ok = await confirm({
      title: `„${name}“ entfernen?`,
      description: "Alle Verbindungen zu diesem Server werden sofort getrennt. Du kannst ihn jederzeit wieder hinzufügen.",
      confirmLabel: "Entfernen",
      tone: "danger",
    });
    if (ok) await removeServer(id);
  }

  async function askRemoveFriend(id: string, name: string) {
    const ok = await confirm({
      title: `${name} entfernen?`,
      description:
        "Die Verbindung wird sofort getrennt. Wer das aktuelle Passwort kennt, kann erneut beitreten. Ändere es vorher, um das zu verhindern.",
      confirmLabel: "Entfernen",
      tone: "danger",
    });
    if (ok) await removeFriend(id);
  }

  return (
    <div className="flex flex-col gap-6">
      <div className="flex flex-col gap-2">
        <ItemGroup label="Hosten">
          <Item
            title="Hosten"
            description={
              !status.enabled ? "Aus – niemand kann sich verbinden" : status.target_ip ? "Freunde können sich verbinden" : "Pausiert"
            }
            trailing={<Switch checked={status.enabled} onCheckedChange={(on) => void setEnabled(on)} label="Hosten" />}
          />
          <Item
            title="Passwort"
            description={status.has_password ? "Festgelegt" : "Noch keins festgelegt"}
            trailing={
              <Button onClick={() => openDialog("password")}>
                <Icon icon={KeyRound} size={16} />
                {status.has_password ? "Ändern" : "Festlegen"}
              </Button>
            }
          />
          <Item
            title="Deine ID"
            description={<Code>{shortId(status.host_id)}</Code>}
            trailing={
              <Button onClick={() => void copyInvite()} aria-label={inviteCopied ? "Einladung kopiert" : "Einladung kopieren"}>
                <Swap swapKey={inviteCopied ? "kopiert" : "kopieren"}>
                  <Icon icon={inviteCopied ? Check : Copy} size={16} />
                  {inviteCopied ? "Kopiert" : "Einladung kopieren"}
                </Swap>
              </Button>
            }
          />
        </ItemGroup>
        <Appear show={(status.enabled || status.target_ip_fixed) && !status.target_ip}>
          <Notice tone="warning" icon={TriangleAlert}>
            {status.target_ip_fixed
              ? "Die gespeicherte Adresse ist gesperrt. Wähle in den Einstellungen die LAN-Adresse des Spielservers."
              : "GameTunnel findet keine LAN-Adresse. Prüfe deine Netzwerkverbindung oder lege in den Einstellungen die Adresse des Spielservers fest."}
          </Notice>
        </Appear>
        <Appear show={status.enabled && !status.has_password}>
          <Notice tone="warning" icon={TriangleAlert}>
            Ohne Passwort kann niemand Neues beitreten.
          </Notice>
        </Appear>
        <p className="px-1 text-xs text-muted">Die Einladung enthält Link und ID. Das Passwort sagst du deinen Freunden getrennt.</p>
      </div>

      <Section
        title="Server"
        action={
          <Button variant="action" onClick={() => openDialog("add-server")}>
            <Icon icon={Plus} size={16} />
            Server
          </Button>
        }
      >
        {detectedProfiles.map((profile) => (
          <Notice
            key={profile.id}
            icon={Radar}
            action={
              <Button onClick={() => void addServer({ profileId: profile.id })} className="-my-1">
                Übernehmen
              </Button>
            }
          >
            {profile.name} läuft auf diesem PC.
          </Notice>
        ))}
        {status.servers.length === 0 ? (
          <EmptyState title="Noch kein Server">Wähle ein Spiel aus der Liste. Die Ports kennt GameTunnel.</EmptyState>
        ) : (
          <ItemGroup label="Server">
            {status.servers.map((server) => {
              const state = serverStatus(server.status);
              return (
                <Item
                  key={server.id}
                  leading={<StatusDot tone={state.tone} />}
                  title={server.name}
                  description={`${state.label} · ${formatPorts(server.ports)}`}
                  trailing={
                    <Button
                      variant="ghost"
                      size="icon"
                      aria-label={`${server.name} entfernen`}
                      onClick={() => void askRemoveServer(server.id, server.name)}
                    >
                      <Icon icon={Trash2} />
                    </Button>
                  }
                />
              );
            })}
          </ItemGroup>
        )}
        {status.target_ip && (
          <p className="px-1 text-xs text-muted">
            GameTunnel erreicht die Server über <Code className="text-xs">{status.target_ip}</Code>
            {status.target_ip_fixed ? " (fest eingestellt)." : " (dieser PC)."}
          </p>
        )}
      </Section>

      <Section title="Freunde">
        {status.friends.length === 0 ? (
          <EmptyState title="Noch niemand dabei">Schick deinen Freunden die Einladung und sag ihnen das Passwort.</EmptyState>
        ) : (
          <ItemGroup label="Freunde">
            {status.friends.map((friend) => (
              <Item
                key={friend.id}
                title={friend.name}
                description={
                  <StatusText tone={friend.online ? "success" : "muted"}>
                    {friend.online ? ["online", formatPath(friend.path)].filter(Boolean).join(" · ") : "offline"}
                  </StatusText>
                }
                trailing={
                  <Button
                    variant="ghost"
                    size="icon"
                    aria-label={`${friend.name} entfernen`}
                    onClick={() => void askRemoveFriend(friend.id, friend.name)}
                  >
                    <Icon icon={UserMinus} />
                  </Button>
                }
              />
            ))}
          </ItemGroup>
        )}
      </Section>

      <PasswordDialog hasPassword={status.has_password} />
      <AddServerDialog />
    </div>
  );
}
