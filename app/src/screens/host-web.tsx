import { Check, Globe, Search, Send, Trash2, TriangleAlert, UserMinus } from "lucide-react";
import type { FormEvent } from "react";

import type { FriendView, HostStatus } from "../requests/host";
import { useConfirm } from "../store/confirm-store";
import { canInvite, canTestCouch, couchGuests, useHostStore } from "../store/host-store";
import { useHttpsStore } from "../store/https-store";
import { useSelfInviteStore } from "../store/self-invite-store";
import { SELF_NAME } from "../store/split-layout";
import { Button } from "../ui/button";
import { Field } from "../ui/field";
import { Icon } from "../ui/icon";
import { Input } from "../ui/input";
import { Item, ItemGroup } from "../ui/item";
import { Dialog, DialogActions } from "../ui/motion/dialog";
import { Notice } from "../ui/notice";
import { OpenError, PlayButton, usePlayGame } from "./browser-play";
import { displayName } from "./format";

type WebGame = HostStatus["web_games"][number];
const COUCH_NAMES = { pong: "Doppel-Pong", window: "Spielfenster", split: "Geteiltes Bild" };

function seatLabel(game: WebGame, id: string) {
  const seat = (game.split_guests?.indexOf(id) ?? -1) + 2;
  return `Platz ${seat} · ${game.full_guests?.includes(id) ? "Ganzes Bild" : "Ausschnitt"}`;
}

export function WebGameForm() {
  const address = useHostStore((s) => s.webAddress);
  const setAddress = useHostStore((s) => s.setWebAddress);
  const ports = useHostStore((s) => s.webPorts);
  const searching = useHostStore((s) => s.findingWeb);
  const detect = useHostStore((s) => s.detectWeb);
  const share = useHostStore((s) => s.shareWeb);
  const busy = useHostStore((s) => s.busy);
  const error = useHostStore((s) => s.formError);
  const setStep = useHostStore((s) => s.setAddStep);

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    void share(String(new FormData(event.currentTarget).get("name") ?? ""));
  }

  return (
    <form className="flex flex-col gap-3" onSubmit={submit}>
      <Field
        label="Lokale Adresse oder Port"
        error={error}
        input={(wiring) => (
          <div className="flex gap-2">
            <Input
              {...wiring}
              name="address"
              value={address}
              onChange={(event) => setAddress(event.target.value)}
              required
              placeholder="localhost:5173 oder 5173"
              className="min-w-0"
              autoComplete="off"
              autoCorrect="off"
              autoCapitalize="none"
              spellCheck={false}
            />
            <Button disabled={busy || searching} onClick={() => void detect()} aria-label="Lokale Server suchen" className="px-3">
              <Icon icon={Search} size={16} />
              {searching ? "Suche…" : "Suchen"}
            </Button>
          </div>
        )}
      />
      {ports && (
        <div className="flex flex-wrap items-center gap-2" role="status">
          <p className="w-full text-sm text-muted">
            {ports.length ? "Adresse wählen" : "Nichts gefunden. Füge die Adresse aus dem Terminal ein."}
          </p>
          {ports.map((port) => (
            <Button key={port} className="px-3 font-mono" onClick={() => setAddress(`localhost:${port}`)}>
              localhost:{port}
            </Button>
          ))}
        </div>
      )}
      <Field
        label="Name (optional)"
        input={(wiring) => <Input {...wiring} name="name" placeholder="Browser-Spiel" maxLength={32} autoComplete="off" />}
      />
      <Notice tone="warning" icon={TriangleAlert}>
        Prüfe die Adresse. Eingeladene Freunde erhalten Zugriff auf den ganzen Server, bei Entwicklungsservern auch auf Quellcode. Lade nur
        Personen ein, denen du vertraust.
      </Notice>
      <DialogActions>
        <Button disabled={busy} onClick={() => setStep("pick")}>
          Zurück
        </Button>
        <Button type="submit" variant="action" disabled={busy || searching || !address.trim()}>
          Hinzufügen
        </Button>
      </DialogActions>
    </form>
  );
}

export function WebGameRow({ game }: { game: WebGame }) {
  const stop = useHostStore((s) => s.stopWeb);
  const confirm = useConfirm();
  const target = { gameId: game.id };

  async function askStop() {
    const ok = await confirm({
      title: `„${game.name}“ entfernen?`,
      description: "Alle Einladungen verfallen. Der Server auf deinem PC läuft weiter.",
      confirmLabel: "Entfernen",
      tone: "danger",
    });
    if (ok) await stop(game.id);
  }

  return (
    <Item
      leading={<Icon icon={Globe} size={32} />}
      title={game.name}
      description={`Browser · localhost:${game.port}`}
      trailing={
        <>
          <PlayButton target={target} label={`${game.name} im Browser öffnen`} />
          <Button variant="ghost" size="icon" aria-label={`${game.name} entfernen`} onClick={() => void askStop()}>
            <Icon icon={Trash2} />
          </Button>
        </>
      }
    >
      <OpenError target={target} />
    </Item>
  );
}

/** Die Runde steht fest. Erst die Wahl einer Person sendet die Einladung. */
export function CouchInvites({ game }: { game: WebGame }) {
  const status = useHostStore((s) => s.status);
  const dialog = useHostStore((s) => s.dialog);
  const open = typeof dialog === "object" && dialog?.inviteTo === game.id;
  const show = useHostStore((s) => s.openCouchInvite);
  const close = useHostStore((s) => s.closeDialog);
  const busy = useHostStore((s) => s.busy);
  const error = useHostStore((s) => s.formError);
  const invite = useHostStore((s) => s.inviteWeb);
  const sent = useHostStore((s) => s.sentInvitation);
  const selfId = useSelfInviteStore((s) => s.id);
  const opening = useHttpsStore((s) => s.busy);
  const confirm = useConfirm();
  const play = usePlayGame();
  if (!status || !game.couch) return null;
  const self = selfId && canTestCouch(game, selfId) ? { friendId: selfId, gameId: game.id } : null;
  const split = game.couch === "split";
  const friends = couchGuests(status, game);
  const sentHere = sent?.gameId === game.id;

  async function inviteSelf() {
    if (!self) return;
    const opened = await play(self, () =>
      confirm({
        title: "Testeinladung annehmen?",
        description:
          "Dein Stream läuft über ein Relay zurück in deinen Browser. Nach 30 Sekunden siehst du die Empfehlung für deine Streamqualität." +
          (game.couch === "pong" ? "" : " Stell Browser und Spiel nebeneinander und wechsle ins Spiel."),
        confirmLabel: "Annehmen",
      }),
    );
    if (opened) close(dialog);
  }

  return (
    <Dialog
      open={open}
      onOpenChange={(value) => (value ? show(game.id) : close())}
      trigger={
        <Button className="ml-auto" disabled={busy || (!status.enabled && !self)} aria-live="polite">
          <Icon icon={sentHere ? Check : Send} size={16} /> {sentHere ? "Gesendet" : "Einladen"}
        </Button>
      }
      title="Wen möchtest du einladen?"
      description={
        self && !friends.length
          ? "Teste die Gastansicht auf diesem PC."
          : split
            ? "Lade jeden Gast einzeln auf seinen reservierten Platz ein."
            : "Wähle einen Freund für diese Runde. Lade nur jemanden ein, dem du vertraust."
      }
    >
      {error && (
        <Notice tone="danger" icon={TriangleAlert}>
          {error}
        </Notice>
      )}
      {self && <OpenError target={self} />}
      {friends.length || self ? (
        <ItemGroup label="Verfügbare Gäste">
          {self && (
            <Item
              title={SELF_NAME}
              description={split ? seatLabel(game, self.friendId) : "Auf diesem PC"}
              trailing={
                <Button disabled={busy || opening} aria-label="Mich selbst einladen" onClick={() => void inviteSelf()}>
                  <Icon icon={Send} size={16} /> {opening ? "Verbinde …" : "Einladen"}
                </Button>
              }
            />
          )}
          {friends.map((friend) => {
            const name = displayName(friend, [...status.friends, { id: status.host_id, name: SELF_NAME }]);
            return (
              <Item
                key={friend.id}
                title={name}
                description={split ? seatLabel(game, friend.id) : "online"}
                trailing={
                  <Button disabled={busy || opening} aria-label={`${name} einladen`} onClick={() => void invite(game.id, friend.id)}>
                    <Icon icon={Send} size={16} /> Einladen
                  </Button>
                }
              />
            );
          })}
        </ItemGroup>
      ) : (
        <p className="text-sm text-muted">
          {split
            ? "Gerade ist kein Gast mit reserviertem Platz online."
            : "Gerade ist niemand verfügbar. Schicke deinen Freunden den Verbindungslink und teile das Passwort getrennt. Zum Mitspielen brauchen sie GameTunnel für Windows."}
        </p>
      )}
    </Dialog>
  );
}

function inviteHint(status: HostStatus, friend: FriendView) {
  if (!status.web_games.length) return "Füge zum Einladen zuerst ein Browser-Spiel oder Couch-Koop hinzu.";
  if (!status.enabled) return "Starte das Hosten, um eine Einladung zu senden.";
  if (!friend.online) return "Du kannst diese Person einladen, sobald sie wieder online ist.";
  if (!friend.web_supported) return "Diese Person braucht die GameTunnel-App für Windows mit Unterstützung für Browser-Spiele.";
  return null;
}

export function FriendActions({ status }: { status: HostStatus }) {
  const open = useHostStore((s) => s.dialog === "friend");
  const close = useHostStore((s) => s.closeDialog);
  const id = useHostStore((s) => s.actionFriendId);
  const busy = useHostStore((s) => s.busy);
  const error = useHostStore((s) => s.formError);
  const invite = useHostStore((s) => s.inviteWeb);
  const remove = useHostStore((s) => s.removeFriend);
  const confirm = useConfirm();
  const friend = status.friends.find((item) => item.id === id);
  if (!friend) return null;
  const games = status.web_games.filter((game) => canInvite(game, friend.id));
  const split = games.some((game) => game.couch === "split");
  const hint = inviteHint(status, friend) ?? (!games.length ? "Alle Plätze in dieser Runde sind bereits vergeben." : null);
  const couch = games.some((game) => game.couch);

  async function askRemoveFriend(person: FriendView) {
    const ok = await confirm({
      title: `${person.name} entfernen?`,
      description:
        "Die Verbindung endet sofort. Wenn dies der letzte Kontakt zu dieser Person ist, wird der Chat auf deinem PC gelöscht. Mit dem aktuellen Passwort ist ein erneuter Beitritt möglich.",
      confirmLabel: "Entfernen",
      tone: "danger",
    });
    if (ok) await remove(person.id);
  }

  return (
    <Dialog
      open={open}
      onOpenChange={(value) => !value && close()}
      title={displayName(friend, status.friends)}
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
      {games.length > 0 && (
        <ItemGroup label="Zum Spiel einladen">
          {games.map((game) => (
            <Item
              key={game.id}
              title={game.couch ? COUCH_NAMES[game.couch] : game.name}
              description={
                game.couch === "split" ? seatLabel(game, friend.id) : game.couch ? "Couch-Koop · 1 Gast" : `localhost:${game.port}`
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
      <Button variant="ghost" disabled={busy} onClick={() => void askRemoveFriend(friend)}>
        <Icon icon={UserMinus} size={16} /> Freund entfernen
      </Button>
    </Dialog>
  );
}
