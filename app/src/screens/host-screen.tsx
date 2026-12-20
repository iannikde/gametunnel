// Reiter „Hosten“: Vom Spiel zur Einladung, dann Server und Freunde verwalten.
import { Check, Copy, Gamepad2, KeyRound, Play, Plus, Settings, Trash2, TriangleAlert, UserMinus } from "lucide-react";

import type { HostStatus, NewServer } from "../requests/host";
import { useAppStore } from "../store/app-store";
import { useConfirm } from "../store/confirm-store";
import { hostStep, useHostStore } from "../store/host-store";
import { Button } from "../ui/button";
import { Code } from "../ui/code";
import { GameIcon } from "../ui/game-icon";
import { Icon } from "../ui/icon";
import { Item, ItemGroup } from "../ui/item";
import { Swap } from "../ui/motion/swap";
import { Notice } from "../ui/notice";
import { Section } from "../ui/section";
import { StatusDot, StatusText } from "../ui/status-text";
import { AddServerDialog } from "./add-server-dialog";
import { formatPath, formatPorts, serverStatus } from "./format";
import { PasswordDialog } from "./password-dialog";

type AddServer = (server: NewServer, label: string) => void;

export function HostScreen() {
  const status = useHostStore((s) => s.status);
  const addServer = useHostStore((s) => s.addServer);
  const confirm = useConfirm();

  if (!status) return null;

  const onAdd: AddServer = (server, label) => {
    void addServer(server, () =>
      confirm({
        title: "Server jetzt freigeben?",
        description: `Du hostest bereits. Alle deine Freunde bekommen sofort Zugriff auf „${label}“.`,
        confirmLabel: "Freigeben",
      }),
    );
  };

  return (
    <div className="flex flex-col gap-4">
      <HostGuide status={status} onAdd={onAdd} />
      {status.servers.length > 0 && <Servers servers={status.servers} />}
      {(status.has_password || status.friends.length > 0) && <Friends status={status} />}
      {(status.servers.length > 0 || status.friends.length > 0) && <ConnectionDetails status={status} />}
      <PasswordDialog hasPassword={status.has_password} />
      <AddServerDialog onAdd={onAdd} />
    </div>
  );
}

function HostGuide({ status, onAdd }: { status: HostStatus; onAdd: AddServer }) {
  const detected = useHostStore((s) => s.detected);
  const profiles = useAppStore((s) => s.profiles);
  const setSettingsOpen = useAppStore((s) => s.setSettingsOpen);
  const openDialog = useHostStore((s) => s.openDialog);
  const setEnabled = useHostStore((s) => s.setEnabled);
  const inviteCopied = useHostStore((s) => s.inviteCopied);
  const copyInvite = useHostStore((s) => s.copyInvite);
  const busy = useHostStore((s) => s.busy);

  const step = hostStep(status);
  const suggestion = step === "game" && detected.length === 1 ? profiles.find((p) => p.id === detected[0]) : undefined;
  const offline = step === "invite" && status.servers.every((server) => server.status === "offline");
  const chooseGame = () => openDialog("add-server");
  const next = {
    game: {
      title: suggestion ? `${suggestion.name} erkannt` : detected.length > 1 ? "Mehrere Spiele erkannt" : "Was spielt ihr?",
      hint: suggestion
        ? "Ist das dein Spielserver? Übernimm ihn oder wähle ein anderes Spiel."
        : "Wähle euer Spiel aus. Den Spielserver startest du selbst.",
      label: suggestion ? "Server übernehmen" : "Spiel auswählen",
      icon: Gamepad2,
      run: suggestion ? () => onAdd({ profileId: suggestion.id }, suggestion.name) : chooseGame,
    },
    password: {
      title: "Wer darf mitspielen?",
      hint: "Lege ein gemeinsames Passwort fest, damit deine Freunde beitreten können.",
      label: "Passwort festlegen",
      icon: KeyRound,
      run: () => openDialog("password"),
    },
    start: {
      title: "Bereit zum Hosten",
      hint: "Beim Start gibst du alle aufgeführten Server für deine Freunde frei.",
      label: "Hosten starten",
      icon: Play,
      run: () => void setEnabled(true),
    },
    invite: {
      title: "Hosten aktiv",
      hint: inviteCopied
        ? "Einladung kopiert. Füge sie in euren Chat ein und teile das Passwort getrennt."
        : "Schick deinen Freunden die Einladung und teile das Passwort getrennt.",
      label: inviteCopied ? "Kopiert" : "Einladung kopieren",
      icon: inviteCopied ? Check : Copy,
      run: () => void copyInvite(),
    },
    network: {
      title: status.enabled ? "Hosten pausiert" : "Verbindung fehlt",
      hint: status.target_ip_fixed
        ? "Die gespeicherte Adresse ist gesperrt. Prüfe in den Einstellungen die Adresse deiner Spielserver."
        : "Prüfe deine Netzwerkverbindung oder lege in den Einstellungen die Adresse des Spielservers fest.",
      label: "Einstellungen öffnen",
      icon: Settings,
      run: () => setSettingsOpen(true),
    },
  }[step];

  return (
    <section className="flex flex-col gap-3 rounded-md border border-border bg-surface p-4">
      <div className="flex items-center justify-between gap-2">
        <h2 className="flex items-center gap-2 text-xl font-semibold">
          {suggestion && <GameIcon profileId={suggestion.id} size={36} />}
          {step === "invite" && <StatusDot tone="success" />}
          {next.title}
        </h2>
        {status.enabled && (
          <Button disabled={busy} onClick={() => void setEnabled(false)} aria-label="Hosten beenden">
            Beenden
          </Button>
        )}
      </div>
      {status.enabled && (step === "game" || step === "password") && <StatusText tone="success">Hosten aktiv</StatusText>}
      <p className="text-sm text-muted" role="status">
        {next.hint}
      </p>
      <Button variant="action" disabled={busy} onClick={next.run}>
        <Swap swapKey={step === "invite" && inviteCopied ? "copied" : "action"}>
          <Icon icon={next.icon} size={16} />
          {next.label}
        </Swap>
      </Button>
      {suggestion && (
        <Button variant="ghost" disabled={busy} onClick={chooseGame}>
          Anderes Spiel wählen
        </Button>
      )}
      {offline && (
        <Notice tone="warning" icon={TriangleAlert}>
          Noch kein Spielserver online. Du kannst schon einladen und den Server vor dem Spielen starten.
        </Notice>
      )}
    </section>
  );
}

function Servers({ servers }: Pick<HostStatus, "servers">) {
  const openDialog = useHostStore((s) => s.openDialog);
  const removeServer = useHostStore((s) => s.removeServer);
  const busy = useHostStore((s) => s.busy);
  const confirm = useConfirm();

  async function askRemoveServer(id: string, name: string) {
    const ok = await confirm({
      title: `„${name}“ entfernen?`,
      description: "Alle Verbindungen zu diesem Server werden sofort getrennt. Du kannst ihn jederzeit wieder hinzufügen.",
      confirmLabel: "Entfernen",
      tone: "danger",
    });
    if (ok) await removeServer(id);
  }

  return (
    <Section
      title="Meine Server"
      action={
        <Button variant="ghost" disabled={busy} onClick={() => openDialog("add-server")}>
          <Icon icon={Plus} size={16} />
          Server hinzufügen
        </Button>
      }
    >
      <ItemGroup label="Meine Server">
        {servers.map((server) => {
          const state = serverStatus(server.status);
          return (
            <Item
              key={server.id}
              leading={<GameIcon profileId={server.profile_id} size={36} />}
              title={server.name}
              description={<StatusText tone={state.tone}>{server.status === "offline" ? "offline" : state.label}</StatusText>}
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
      {servers.some((server) => server.profile_id === "valheim") && (
        <Notice tone="warning" icon={TriangleAlert}>
          Valheim funktioniert über GameTunnel nur ohne Crossplay. Mit Crossplay teilst du den Beitrittscode aus dem Spiel.
        </Notice>
      )}
    </Section>
  );
}

function Friends({ status }: { status: HostStatus }) {
  const openDialog = useHostStore((s) => s.openDialog);
  const removeFriend = useHostStore((s) => s.removeFriend);
  const busy = useHostStore((s) => s.busy);
  const confirm = useConfirm();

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
    <Section
      title="Freunde"
      action={
        status.has_password && (
          <Button variant="ghost" disabled={busy} onClick={() => openDialog("password")}>
            <Icon icon={KeyRound} size={16} />
            Passwort ändern
          </Button>
        )
      }
    >
      {status.friends.length === 0 ? (
        <p className="text-sm text-muted">Hier siehst du, wer deiner Einladung folgt.</p>
      ) : (
        <ItemGroup label="Freunde">
          {status.friends.map((friend) => (
            <Item
              key={friend.id}
              title={friend.name}
              description={<StatusText tone={friend.online ? "success" : "muted"}>{friend.online ? "online" : "offline"}</StatusText>}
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
  );
}

function ConnectionDetails({ status }: { status: HostStatus }) {
  return (
    <details className="text-sm text-muted">
      <summary className="py-2">Verbindungsdetails</summary>
      <div className="flex flex-col gap-2 wrap-anywhere">
        <p>
          Deine ID <Code>{status.host_id}</Code>
        </p>
        {status.target_ip && (
          <p>
            Serveradresse <Code>{status.target_ip}</Code> {status.target_ip_fixed ? "(fest eingestellt)" : "(dieser PC)"}
          </p>
        )}
        {status.servers.map((server) => (
          <p key={server.id}>
            {server.name} · <Code>{formatPorts(server.ports)}</Code>
          </p>
        ))}
        {status.friends.map((friend) =>
          friend.online && friend.path ? (
            <p key={friend.id}>
              {friend.name} · {formatPath(friend.path)}
            </p>
          ) : null,
        )}
      </div>
    </details>
  );
}
