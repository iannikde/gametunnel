// Einem Host beitreten: Einladung oder ID einfügen, Passwort eingeben.
import type { FormEvent } from "react";

import { useFriendStore } from "../store/friend-store";
import { Button } from "../ui/button";
import { Code } from "../ui/code";
import { Field } from "../ui/field";
import { Input } from "../ui/input";
import { Dialog, DialogActions, DialogClose } from "../ui/motion/dialog";
import { PasswordInput } from "./password-input";

export function AddHostDialog() {
  const open = useFriendStore((s) => s.addOpen);
  const draft = useFriendStore((s) => s.addDraft);
  const formError = useFriendStore((s) => s.formError);
  const busy = useFriendStore((s) => s.busy);
  const closeAdd = useFriendStore((s) => s.closeAdd);
  const addHost = useFriendStore((s) => s.addHost);

  function onSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    void addHost(draft || String(form.get("invite") ?? ""), String(form.get("password") ?? ""));
  }

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => !next && closeAdd()}
      title={draft ? "Einladung erhalten" : "Einladung öffnen"}
      description="Verbinde dich nur mit Personen, denen du vertraust."
    >
      <form key={draft} className="flex flex-col gap-4" onSubmit={onSubmit}>
        {draft ? (
          <>
            <details className="text-sm text-muted">
              <summary className="cursor-pointer">Einladung prüfen</summary>
              <Code className="break-all">{draft}</Code>
            </details>
            {formError && (
              <p role="alert" className="text-sm text-danger">
                {formError}
              </p>
            )}
          </>
        ) : (
          <Field
            label="Einladung"
            description="Füge die ganze Nachricht, den Link oder die ID ein."
            error={formError}
            input={(wiring) => (
              <Input {...wiring} name="invite" placeholder="Nachricht hier einfügen" autoComplete="off" spellCheck={false} required />
            )}
          />
        )}
        <Field
          label="Passwort"
          description="Nur beim ersten Mal nötig. Frag die Person, die dich eingeladen hat."
          input={(wiring) => <PasswordInput {...wiring} autoComplete="current-password" />}
        />
        <DialogActions>
          <DialogClose>Abbrechen</DialogClose>
          <Button type="submit" variant="action" disabled={busy}>
            Verbinden
          </Button>
        </DialogActions>
      </form>
    </Dialog>
  );
}
