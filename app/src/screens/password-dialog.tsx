// Passwort festlegen oder ändern.
import type { FormEvent } from "react";

import { useHostStore } from "../store/host-store";
import { Button } from "../ui/button";
import { Field } from "../ui/field";
import { Input } from "../ui/input";
import { Dialog, DialogActions, DialogClose } from "../ui/motion/dialog";

export function PasswordDialog({ hasPassword }: { hasPassword: boolean }) {
  const open = useHostStore((s) => s.dialog === "password");
  const formError = useHostStore((s) => s.formError);
  const busy = useHostStore((s) => s.busy);
  const closeDialog = useHostStore((s) => s.closeDialog);
  const savePassword = useHostStore((s) => s.savePassword);

  function onSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const password = String(new FormData(event.currentTarget).get("password") ?? "");
    void savePassword(password);
  }

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => !next && closeDialog()}
      title={hasPassword ? "Passwort ändern" : "Passwort festlegen"}
      description="Freunde brauchen es nur beim ersten Verbinden. Wer schon dabei ist, bleibt dabei."
    >
      <form className="flex flex-col gap-4" onSubmit={onSubmit}>
        <Field
          label="Neues Passwort"
          description="Am besten ein paar Wörter, z. B. „Gras-Tisch-42“."
          error={formError}
          input={(wiring) => <Input {...wiring} name="password" type="text" autoComplete="off" spellCheck={false} required />}
        />
        <DialogActions>
          <DialogClose>Abbrechen</DialogClose>
          <Button type="submit" variant="action" disabled={busy}>
            Speichern
          </Button>
        </DialogActions>
      </form>
    </Dialog>
  );
}
