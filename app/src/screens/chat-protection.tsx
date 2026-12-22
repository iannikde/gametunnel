import { LockKeyhole, ShieldCheck, TriangleAlert } from "lucide-react";
import type { FormEvent } from "react";

import type { ChatView } from "../requests/chat";
import { PASSWORD_PATTERN, useChatStore } from "../store/chat-store";
import { Button } from "../ui/button";
import { Field } from "../ui/field";
import { Icon } from "../ui/icon";
import { DialogActions } from "../ui/motion/dialog";
import { Notice } from "../ui/notice";
import { PasswordInput } from "./password-input";

export function ChatProtectionControl({ protection }: { protection: ChatView["protection"] }) {
  const busy = useChatStore((s) => s.busy);
  const setSetup = useChatStore((s) => s.setSetup);
  const lock = useChatStore((s) => s.lock);
  return protection === "plain" ? (
    <Button disabled={busy} onClick={() => setSetup(true)}>
      <Icon icon={ShieldCheck} size={16} /> Alle Chats schützen
    </Button>
  ) : (
    <Button disabled={busy} onClick={() => void lock()}>
      <Icon icon={LockKeyhole} size={16} /> Alle Chats sperren
    </Button>
  );
}

export function ChatPasswordForm({ setup }: { setup: boolean }) {
  const busy = useChatStore((s) => s.busy);
  const setSetup = useChatStore((s) => s.setSetup);
  const protect = useChatStore((s) => s.protect);
  const unlock = useChatStore((s) => s.unlock);
  const close = useChatStore((s) => s.close);

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const fields = new FormData(form);
    const password = String(fields.get("password") ?? "");
    const repeat = String(fields.get("repeat") ?? "");
    if (!setup || password === repeat) form.reset();
    if (setup) void protect(password, repeat);
    else void unlock(password);
  }

  return (
    <form method="post" className="flex flex-col gap-3" onSubmit={submit}>
      {setup ? (
        <>
          <p>GameTunnel verschlüsselt alle bisherigen und neuen Chats auf diesem PC. Das Passwort gilt nur für dich.</p>
          <Notice tone="warning" icon={TriangleAlert}>
            Bewahre das Passwort sicher auf. Du kannst es weder ändern noch wiederherstellen. Der Schutz lässt sich später nicht abschalten.
          </Notice>
        </>
      ) : (
        <p>Solange deine Chats gesperrt sind, kannst du keine Nachrichten senden oder empfangen.</p>
      )}
      <Field
        label={setup ? "Neues Chat-Passwort (12 bis 256 Zeichen)" : "Chat-Passwort"}
        input={(wiring) => (
          <PasswordInput
            {...wiring}
            autoFocus
            autoComplete={setup ? "new-password" : "current-password"}
            pattern={setup ? PASSWORD_PATTERN : undefined}
            title={setup ? "12 bis 256 Zeichen, mehr als nur Leerzeichen" : undefined}
            required
            disabled={busy}
          />
        )}
      />
      {setup && (
        <Field
          label="Passwort wiederholen"
          input={(wiring) => <PasswordInput {...wiring} name="repeat" autoComplete="new-password" required disabled={busy} />}
        />
      )}
      <p className="text-sm text-muted">Alle Chats bleiben entsperrt, bis du sie sperrst oder GameTunnel beendest.</p>
      <DialogActions>
        <Button disabled={busy} onClick={() => (setup ? setSetup(false) : close())}>
          Abbrechen
        </Button>
        <Button variant="action" disabled={busy} type="submit">
          {busy ? "Bitte warten …" : setup ? "Alle verschlüsseln" : "Entsperren"}
        </Button>
      </DialogActions>
    </form>
  );
}
