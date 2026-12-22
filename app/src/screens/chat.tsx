import { Check, LockKeyhole, MessageCircle, MessageCircleMore, Pencil, Send, Trash2, TriangleAlert } from "lucide-react";
import type { FormEvent } from "react";

import type { ChatView } from "../requests/chat";
import { useChatStore } from "../store/chat-store";
import { useConfirm } from "../store/confirm-store";
import { useFriendStore } from "../store/friend-store";
import { useHostStore } from "../store/host-store";
import { Button } from "../ui/button";
import { cx } from "../ui/cx";
import { Field } from "../ui/field";
import { Icon } from "../ui/icon";
import { Input } from "../ui/input";
import { Dialog } from "../ui/motion/dialog";
import { Notice } from "../ui/notice";
import { ChatPasswordForm, ChatProtectionControl } from "./chat-protection";
import { displayName } from "./format";

type Contact = { id: string; name: string };

export function ChatButton({ id, name }: Contact) {
  const open = useChatStore((s) => s.open);
  const unread = useChatStore((s) => s.unread.includes(id));
  const label = unread ? `Neue Nachricht von ${name}` : `Chat mit ${name} öffnen`;
  return (
    <Button
      variant={unread ? "action" : "ghost"}
      size="icon"
      aria-haspopup="dialog"
      aria-label={label}
      title={label}
      onClick={() => void open({ id, name })}
    >
      <Icon icon={unread ? MessageCircleMore : MessageCircle} />
    </Button>
  );
}

/** Ein Hinweis für beide Reiter. Nachrichtentexte erscheinen erst beim Öffnen. */
export function UnreadChat() {
  const unread = useChatStore((s) => s.unread);
  const guests = useHostStore((s) => s.status?.friends);
  const hosts = useFriendStore((s) => s.status?.hosts);
  const open = useChatStore((s) => s.open);
  const contacts = [...(guests ?? []), ...(hosts ?? [])];
  const person = contacts.find(({ id }) => unread.includes(id));
  if (!person) return null;
  const name = displayName(person, contacts);
  return (
    <Button
      aria-label={`Neue Nachricht von ${name}`}
      aria-haspopup="dialog"
      title={`Neue Nachricht von ${name}`}
      className="min-w-0 shrink px-3"
      onClick={() => void open({ id: person.id, name })}
    >
      <Icon icon={MessageCircleMore} size={16} className="shrink-0" />
      <span className="max-w-32 truncate">{name}</span>
    </Button>
  );
}

const unavailable = {
  offline: "Offline. Ihr könnt schreiben, sobald ihr wieder verbunden seid.",
  unsupported: "Der Chat fehlt auf der anderen Seite. Aktualisiert GameTunnel auf beiden PCs.",
  relay: "Keine direkte Verbindung. Der Chat wartet, bis eure PCs sich direkt erreichen.",
};

function ChatStatus({ status }: { status?: ChatView["status"] }) {
  if (!status) return null;
  if (status !== "direct") return <span role="status">{unavailable[status]}</span>;
  return (
    <span role="status" className="inline-flex items-center gap-1.5 text-success">
      <Icon icon={LockKeyhole} size={14} /> Direkt und Ende-zu-Ende verschlüsselt
    </span>
  );
}

function Composer() {
  const draft = useChatStore((s) => s.draft);
  const setDraft = useChatStore((s) => s.setDraft);
  const send = useChatStore((s) => s.send);
  const busy = useChatStore((s) => s.busy);
  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    void send();
  }
  return (
    <form onSubmit={submit} method="post" className="shrink-0" aria-label="Nachricht senden">
      <Field
        label={busy ? "Nachricht wird gesendet …" : "Nachricht"}
        input={(wiring) => (
          <div className="flex items-center gap-2">
            <Input
              {...wiring}
              name="message"
              placeholder="Nachricht schreiben …"
              autoFocus
              value={draft}
              readOnly={busy}
              onChange={(event) => setDraft(event.target.value)}
              className="min-w-0"
              maxLength={1000}
              autoComplete="off"
              enterKeyHint="send"
              required
            />
            <Button variant="action" size="icon" aria-label="Senden" title="Senden" type="submit" disabled={busy || !draft.trim()}>
              <Icon icon={Send} />
            </Button>
          </div>
        )}
      />
    </form>
  );
}

const time = new Intl.DateTimeFormat("de-DE", { hour: "2-digit", minute: "2-digit", day: "numeric", month: "numeric" });

function useChatDeletion(name: string) {
  const remove = useChatStore((s) => s.remove);
  const confirm = useConfirm();
  return (messageId?: string) => {
    void remove(
      () =>
        confirm({
          title: messageId ? "Nachricht bei dir löschen?" : "Ganzen Verlauf bei dir löschen?",
          description: `Nur die Kopie auf diesem PC wird gelöscht. Bei ${name} bleibt der Verlauf erhalten.`,
          confirmLabel: "Bei mir löschen",
          tone: "danger",
        }),
      messageId,
    );
  };
}

function History({ name, view }: { name: string; view: ChatView }) {
  const { messages } = view;
  const editing = useChatStore((s) => s.editing);
  const setEditing = useChatStore((s) => s.setEditing);
  const busy = useChatStore((s) => s.busy);
  const askDelete = useChatDeletion(name);
  return (
    <>
      {/* Der äußere Behälter verankert die Liste unten. Die Lesereihenfolge bleibt chronologisch. */}
      <div
        role="log"
        aria-label="Chatverlauf"
        tabIndex={0}
        className="flex h-56 min-h-24 flex-col-reverse overflow-y-auto overscroll-contain rounded-sm bg-background p-3"
      >
        {messages.length === 0 ? (
          <p className="m-auto text-sm text-muted">Noch keine Nachrichten</p>
        ) : (
          <div className="flex shrink-0 flex-col gap-3">
            {messages.map(({ id, mine, timestamp, text }) => (
              <div key={id} className={cx("flex items-center gap-1", mine && "justify-end")}>
                <div
                  className={cx("min-w-0 max-w-4/5 rounded-md px-3 py-2", mine ? "bg-action text-action-foreground" : "bg-surface-strong")}
                >
                  <p className="text-xs opacity-80">
                    <bdi>{mine ? "Du" : name}</bdi> · {time.format(timestamp)}
                  </p>
                  <p dir="auto" className="select-text wrap-anywhere whitespace-pre-wrap">
                    {text}
                  </p>
                </div>
                {editing && (
                  <Button
                    variant="ghost"
                    size="icon"
                    aria-label={`Nachricht von ${mine ? "dir" : name} (${time.format(timestamp)}) löschen`}
                    title="Bei mir löschen"
                    disabled={busy}
                    onClick={() => askDelete(id)}
                  >
                    <Icon icon={Trash2} size={16} />
                  </Button>
                )}
              </div>
            ))}
          </div>
        )}
      </div>
      {!editing && (
        <p className="-mb-2 text-xs text-muted">
          Bis zu 200 Nachrichten pro Chat auf diesem PC {view.protection === "plain" ? "im Klartext." : "verschlüsselt."}
        </p>
      )}
      <div className="flex shrink-0 items-center justify-between gap-2">
        {editing ? (
          <Button variant="ghost" className="px-2 text-danger" onClick={() => askDelete()} disabled={busy}>
            <Icon icon={Trash2} size={16} /> Alle löschen
          </Button>
        ) : (
          <ChatProtectionControl protection={view.protection} />
        )}
        {!!messages.length && (
          <Button variant="ghost" className="px-2" onClick={() => setEditing(!editing)} disabled={busy}>
            <Icon icon={editing ? Check : Pencil} size={16} />
            {editing ? "Fertig" : "Bearbeiten"}
          </Button>
        )}
      </div>
    </>
  );
}

export function ChatDialog() {
  const peer = useChatStore((s) => s.peer);
  const close = useChatStore((s) => s.close);
  const view = useChatStore((s) => s.view);
  const editing = useChatStore((s) => s.editing);
  const setup = useChatStore((s) => s.setup);
  const error = useChatStore((s) => s.error);
  const refresh = useChatStore((s) => s.refresh);
  const askDelete = useChatDeletion(peer?.name ?? "");
  const locked = view?.protection === "locked";
  return (
    <Dialog
      open={!!peer}
      onOpenChange={(value) => !value && close()}
      title={setup ? "Alle Chats schützen" : locked ? "Chats gesperrt" : `Chat mit ${peer?.name ?? ""}`}
      description={setup || locked ? undefined : <ChatStatus status={view?.status} />}
    >
      {error && (
        <Notice tone="danger" icon={TriangleAlert}>
          {error}
        </Notice>
      )}
      {setup || locked ? (
        <ChatPasswordForm key={setup ? "protect" : "unlock"} setup={setup} />
      ) : peer && view ? (
        <>
          <History name={peer.name} view={view} />
          {!editing && view.status === "direct" && <Composer />}
        </>
      ) : error ? (
        <>
          <Button onClick={() => void refresh()}>Erneut versuchen</Button>
          <Button variant="ghost" onClick={() => askDelete()}>
            Lokalen Verlauf löschen
          </Button>
        </>
      ) : (
        <p role="status">Chat wird geladen …</p>
      )}
    </Dialog>
  );
}
