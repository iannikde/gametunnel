// Reiter „Hosten“: Vom Spiel zur Einladung, dann Server und Freunde verwalten.
import { Check, Copy, Ellipsis, Gamepad2, Globe, KeyRound, Play, Plus, Settings, Sofa, Trash2, TriangleAlert } from "lucide-react";

import type { HostStatus, NewServer } from "../requests/host";
import { useAppStore } from "../store/app-store";
import { useConfirm } from "../store/confirm-store";
import { useDisplayStore } from "../store/display-store";
import { canTestCouch, hostStep, useHostStore } from "../store/host-store";
import { useSelfInviteStore } from "../store/self-invite-store";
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
import { ChatButton } from "./chat";
import { CouchRow } from "./couch";
import { displayName, formatPath, formatPorts, peerVersion, serverStatus } from "./format";
import { FriendActions, WebGameRow } from "./host-web";
import { PasswordDialog } from "./password-dialog";

type AddServer = (server: NewServer, label: string) => void;

export function HostScreen() {
  const status = useHostStore((s) => s.status);
  const addServer = useHostStore((s) => s.addServer);
  const confirm = useConfirm();

  if (!status) return null;
  const hasGames = status.servers.length > 0 || status.web_games.length > 0;
  const inviteFirst =
    status.enabled && status.web_games.length > 0 && !status.web_games.some((game) => game.couch) && status.friends.length > 0;
  const friends = (status.has_password || status.friends.length > 0) && <Friends status={status} />;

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
      {inviteFirst && friends}
      {hasGames && <Servers servers={status.servers} web_games={status.web_games} />}
      {!inviteFirst && friends}
      {(hasGames || status.friends.length > 0) && <ConnectionDetails status={status} />}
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
  const couchLobby = useHostStore((s) => s.couchLobby);
  const cancelLobby = useHostStore((s) => s.cancelCouchLobby);

  const selfId = useSelfInviteStore((s) => s.id);
  const test = !status.enabled && status.web_games.some((game) => canTestCouch(game, selfId));
  const step = hostStep(status, couchLobby);
  const suggestion = step === "game" && detected.length === 1 ? profiles.find((p) => p.id === detected[0]) : undefined;
  const hasWeb = status.web_games.length > 0;
  const hasCouch = status.web_games.some((game) => game.couch);
  const split = status.web_games.some((game) => game.couch === "split");
  const waiting = couchLobby && !hasCouch;
  const offline =
    step === "invite" && !hasWeb && status.servers.length > 0 && status.servers.every((server) => server.status === "offline");
  const chooseGame = () => openDialog("add-server");

  function startHint() {
    if (test)
      return status.servers.length
        ? "Beim Hosten gibst du alle Spielserver frei."
        : "Starte das Hosten, wenn du Freunde einladen möchtest.";
    if (waiting && !status.servers.length && !hasWeb)
      return "Verbinde zuerst deine Freunde. Das Spielfenster teilst du später im Couch-Koop.";
    if (hasCouch)
      return status.servers.length
        ? "Du gibst alle Spielserver frei. Zum Couch-Koop lädst du danach direkt beim Spiel ein."
        : "Starte das Hosten. Wähle dann beim Spiel „Einladen“.";
    if (!hasWeb) return "Beim Start gibst du alle aufgeführten Server für deine Freunde frei.";
    return status.servers.length
      ? "Deine Spielserver sind für alle Freunde erreichbar. Zum Browser-Spiel lädst du einzeln ein."
      : "Nach dem Start kannst du einzelne Freunde zum Browser-Spiel einladen.";
  }

  function inviteHint() {
    if (inviteCopied) return "Einladung kopiert. Füge sie in euren Chat ein und teile das Passwort getrennt.";
    if (split) return "Die Plätze sind reserviert. Wähle beim Spiel „Einladen“ und lade jeden Gast einzeln ein.";
    if (waiting) return "Schicke deinen Freunden den Link und das Passwort getrennt. Sobald sie online sind, richte Couch-Koop ein.";
    if (hasCouch) return "Wähle beim Spiel „Einladen“. Neue Freunde brauchen zuerst den Verbindungslink und das Passwort.";
    if (hasWeb) return "Neue Freunde verbinden sich per Link und Passwort. Lade sie danach über die drei Punkte zum Spiel ein.";
    return "Schick deinen Freunden die Einladung und teile das Passwort getrennt.";
  }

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
      hint: startHint(),
      label: "Hosten starten",
      icon: Play,
      run: () => void setEnabled(true),
    },
    invite: {
      title: "Hosten aktiv",
      hint: inviteHint(),
      label: inviteCopied ? "Kopiert" : hasWeb || waiting ? "Verbindungslink kopieren" : "Einladung kopieren",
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
            {hasCouch ? "Hosten beenden" : "Beenden"}
          </Button>
        )}
      </div>
      {status.enabled && (step === "game" || step === "password") && <StatusText tone="success">Hosten aktiv</StatusText>}
      <p className="text-sm text-muted" role="status">
        {test && "Zum Testen reicht „Einladen“ beim Spiel. "}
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
      {waiting && !status.enabled && (
        <Button variant="ghost" disabled={busy} onClick={cancelLobby}>
          Zurück zur Spielauswahl
        </Button>
      )}
      {(step === "game" || (waiting && step === "invite")) && (
        <div className="flex flex-wrap gap-2">
          {waiting ? (
            <Button className="flex-1 px-2" disabled={busy} onClick={chooseGame}>
              Spiel auswählen
            </Button>
          ) : (
            <Button
              className="flex-1 px-2"
              aria-label="Browser-Spiel hinzufügen"
              disabled={busy}
              onClick={() => openDialog("add-server", "web")}
            >
              <Icon icon={Globe} size={16} /> Browser-Spiel
            </Button>
          )}
          <Button className="flex-1 px-2" disabled={busy} onClick={() => openDialog("add-server", "couch")}>
            <Icon icon={Sofa} size={16} /> Couch-Koop
          </Button>
        </div>
      )}
      {offline && (
        <Notice tone="warning" icon={TriangleAlert}>
          Noch kein Spielserver online. Du kannst schon einladen und den Server vor dem Spielen starten.
        </Notice>
      )}
    </section>
  );
}

function Servers({ servers, web_games: games }: Pick<HostStatus, "servers" | "web_games">) {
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
      title="Meine Spiele"
      action={
        <Button variant="ghost" disabled={busy} onClick={() => openDialog("add-server")}>
          <Icon icon={Plus} size={16} />
          Hinzufügen
        </Button>
      }
    >
      <ItemGroup label="Meine Spiele">
        {games
          .filter((game) => game.couch)
          .map((game) => (
            <CouchRow key={game.id} game={game} />
          ))}
        {games
          .filter((game) => !game.couch)
          .map((game) => (
            <WebGameRow key={game.id} game={game} />
          ))}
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
  const showPeerVersions = useDisplayStore((s) => s.enabled);
  const openDialog = useHostStore((s) => s.openDialog);
  const openFriend = useHostStore((s) => s.openFriend);
  const sent = useHostStore((s) => s.sentInvitation);
  const invited = sent && status.web_games.some((game) => game.id === sent.gameId) ? sent.friendId : null;
  const busy = useHostStore((s) => s.busy);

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
          {status.friends.map((friend) => {
            const name = displayName(friend, status.friends);
            const version = peerVersion(friend, showPeerVersions);
            return (
              <Item
                key={friend.id}
                title={name}
                onContextMenu={(event) => {
                  event.preventDefault();
                  if (!busy) openFriend(friend.id);
                }}
                description={
                  <span role="status" className="flex flex-wrap items-center gap-x-1.5 whitespace-normal">
                    <StatusText tone={friend.online ? "success" : "muted"}>
                      {!friend.online ? "offline" : invited === friend.id ? "Einladung gesendet" : "online"}
                    </StatusText>
                    {version && <span className="wrap-anywhere">· {version}</span>}
                  </span>
                }
                trailing={
                  <>
                    <ChatButton id={friend.id} name={name} />
                    <Button
                      variant="ghost"
                      size="icon"
                      aria-label={`Aktionen für ${name}`}
                      aria-haspopup="dialog"
                      disabled={busy}
                      onClick={() => openFriend(friend.id)}
                    >
                      <Icon icon={Ellipsis} />
                    </Button>
                  </>
                }
              />
            );
          })}
        </ItemGroup>
      )}
      <FriendActions status={status} />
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
