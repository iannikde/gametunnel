// Freundesliste für beide Reiter: Wer ist da, wer hostet, wen kann ich einladen?
import { Ellipsis, Gamepad2, Play, Send, TriangleAlert, UserMinus } from "lucide-react";
import type { ReactNode } from "react";

import type { HostStatus } from "../requests/host";
import { useAppStore } from "../store/app-store";
import { useConfirm } from "../store/confirm-store";
import { contacts, isOnline, type Contact } from "../store/contacts";
import { useDisplayStore } from "../store/display-store";
import { useFriendStore } from "../store/friend-store";
import { canInvite, hostStep, useHostStore } from "../store/host-store";
import { Button } from "../ui/button";
import { Icon } from "../ui/icon";
import { Item, ItemGroup } from "../ui/item";
import { Dialog } from "../ui/motion/dialog";
import { Notice } from "../ui/notice";
import { Section } from "../ui/section";
import { StatusText } from "../ui/status-text";
import { ChatButton } from "./chat";
import { contactStatus, displayName, peerVersion } from "./format";
import { COUCH_NAMES, seatLabel } from "./host-web";

/** Was die nächste Einladung verhindert. `null`, wenn sie sofort möglich ist. */
export function inviteHint(status: HostStatus, { guest, name }: Contact) {
  if (!guest) return `Du spielst bei ${name} mit. Für deine eigenen Spiele braucht ${name} einmal deinen Link und dein Passwort.`;
  if (!status.web_games.length) return "Füge zum Einladen zuerst ein Browser-Spiel oder Couch-Koop hinzu.";
  if (!status.enabled)
    return (
      "Starte das Hosten, um eine Einladung zu senden." + (status.servers.length ? " Dabei gibst du auch alle deine Spielserver frei." : "")
    );
  if (!guest.online) return "Du kannst diese Person einladen, sobald sie wieder online ist.";
  if (!guest.web_supported) return "Diese Person braucht die GameTunnel-App für Windows mit Unterstützung für Browser-Spiele.";
  if (!status.web_games.some((game) => canInvite(game, guest.id))) return "Alle Plätze in dieser Runde sind bereits vergeben.";
  return null;
}

export function Friends({ action }: { action?: ReactNode }) {
  const hosting = useHostStore((s) => s.status);
  const joining = useFriendStore((s) => s.status);
  const showPeerVersions = useDisplayStore((s) => s.enabled);
  const openFriend = useHostStore((s) => s.openFriend);
  const sent = useHostStore((s) => s.sentInvitation);
  const busy = useHostStore((s) => s.busy);
  const invited = sent && hosting?.web_games.some((game) => game.id === sent.gameId) ? sent.friendId : null;
  const people = contacts(hosting, joining);

  return (
    <Section title="Freunde" action={action}>
      {people.length === 0 ? (
        <p className="text-sm text-muted">Hier siehst du, wer deiner Einladung folgt.</p>
      ) : (
        <ItemGroup label="Freunde">
          {people.map((person) => {
            const name = displayName(person, people);
            const version = peerVersion(person, showPeerVersions);
            const state = contactStatus(person);
            return (
              <Item
                key={person.id}
                title={name}
                onContextMenu={(event) => {
                  event.preventDefault();
                  if (!busy) openFriend(person.id);
                }}
                description={
                  <span role="status" className="flex flex-wrap items-center gap-x-1.5 whitespace-normal">
                    <StatusText tone={state.tone}>
                      {isOnline(person) && invited === person.id ? "Einladung gesendet" : state.label}
                    </StatusText>
                    {version && <span className="wrap-anywhere">· {version}</span>}
                  </span>
                }
                trailing={
                  <>
                    <ChatButton id={person.id} name={name} />
                    <Button
                      variant="ghost"
                      size="icon"
                      aria-label={`Aktionen für ${name}`}
                      aria-haspopup="dialog"
                      disabled={busy}
                      onClick={() => openFriend(person.id)}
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
      {hosting && <FriendActions status={hosting} people={people} />}
    </Section>
  );
}

function FriendActions({ status, people }: { status: HostStatus; people: Contact[] }) {
  const open = useHostStore((s) => s.dialog === "friend");
  const close = useHostStore((s) => s.closeDialog);
  const id = useHostStore((s) => s.actionFriendId);
  const busy = useHostStore((s) => s.busy);
  const error = useHostStore((s) => s.formError);
  const invite = useHostStore((s) => s.inviteWeb);
  const setEnabled = useHostStore((s) => s.setEnabled);
  const remove = useHostStore((s) => s.removeFriend);
  const selectHost = useFriendStore((s) => s.selectHost);
  const setTab = useAppStore((s) => s.setTab);
  const confirm = useConfirm();
  const person = people.find((item) => item.id === id);
  if (!person) return null;
  const { guest, host } = person;
  const name = displayName(person, people);
  const games = guest ? status.web_games.filter((game) => canInvite(game, guest.id)) : [];
  const split = games.some((game) => game.couch === "split");
  const couch = games.some((game) => game.couch);
  const hint = inviteHint(status, { ...person, name });

  async function askRemove() {
    const ok = await confirm({
      title: `${name} entfernen?`,
      description:
        "Die Verbindung endet sofort, und euer Chat wird auf deinem PC gelöscht." +
        (host ? " Du verlässt auch alle Spiele dieser Person." : "") +
        " Mit Einladung und Passwort könnt ihr euch wieder verbinden.",
      confirmLabel: "Entfernen",
      tone: "danger",
    });
    if (ok) await remove(person!.id);
  }

  function showGames() {
    selectHost(person!.id);
    setTab("join");
    close();
  }

  return (
    <Dialog
      open={open}
      onOpenChange={(value) => !value && close()}
      title={name}
      description={
        hint ??
        (split
          ? "Beim geteilten Bild lädst du diese Person auf ihren reservierten Platz ein." +
            (games.length > 1 ? " Bei Browser-Spielen teilst du den ganzen Server." : "")
          : couch
            ? "Lade nur vertraute Freunde ein. Couch-Koop erlaubt einen Gast pro Runde. Bei Browser-Spielen teilst du den ganzen Server."
            : "Lade nur vertraute Freunde ein. Sie bekommen Zugriff auf den ganzen ausgewählten Server. Zum Mitspielen brauchen sie Windows.")
      }
    >
      {error && (
        <Notice tone="danger" icon={TriangleAlert}>
          {error}
        </Notice>
      )}
      {host?.state.kind === "online" && (
        <Button onClick={showGames}>
          <Icon icon={Gamepad2} size={16} /> Spiele von {name} ansehen
        </Button>
      )}
      {games.length > 0 && hostStep(status) === "start" && (
        <Button variant="action" disabled={busy} onClick={() => void setEnabled(true)}>
          <Icon icon={Play} size={16} /> Hosten starten
        </Button>
      )}
      {games.length > 0 && (
        <ItemGroup label="Zum Spiel einladen">
          {games.map((game) => (
            <Item
              key={game.id}
              title={game.couch ? COUCH_NAMES[game.couch] : game.name}
              description={
                game.couch === "split" ? seatLabel(game, person.id) : game.couch ? "Couch-Koop · 1 Gast" : `localhost:${game.port}`
              }
              trailing={
                <Button disabled={busy || !!hint} aria-label={`Zu ${game.name} einladen`} onClick={() => void invite(game.id)}>
                  <Icon icon={Send} size={16} /> Einladen
                </Button>
              }
            />
          ))}
        </ItemGroup>
      )}
      <Button variant="ghost" disabled={busy} onClick={() => void askRemove()}>
        <Icon icon={UserMinus} size={16} /> Freund entfernen
      </Button>
    </Dialog>
  );
}
