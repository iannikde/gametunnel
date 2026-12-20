// Passwort festlegen oder ändern.
import type { FormEvent } from "react";

import { useHostStore } from "../store/host-store";
import { Button } from "../ui/button";
import { Field } from "../ui/field";
import { Dialog, DialogActions, DialogClose } from "../ui/motion/dialog";
import { PasswordInput } from "./password-input";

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
      description={
        hasPassword
          ? "Deine bisherigen Freunde behalten ihren Zugang. Neue Freunde brauchen das neue Passwort."
          : "Deine Freunde brauchen dieses Passwort beim ersten Beitritt. Teile es getrennt von der Einladung."
      }
    >
      <form className="flex flex-col gap-4" onSubmit={onSubmit}>
        <Field
          label="GameTunnel-Passwort"
          description="Nimm mehrere zufällige Wörter. Verwende dieses Passwort nur hier."
          error={formError}
          input={(wiring) => <PasswordInput {...wiring} autoComplete="new-password" required />}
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
