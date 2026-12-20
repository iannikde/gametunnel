// Einem Host beitreten: Einladung oder ID einfügen, Passwort eingeben.
import type { FormEvent } from "react";

import { useFriendStore } from "../store/friend-store";
import { Button } from "../ui/button";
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
    void addHost(String(form.get("invite") ?? ""), String(form.get("password") ?? ""));
  }

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => !next && closeAdd()}
      title="Host hinzufügen"
      description="Die Einladung und das Passwort bekommst du vom Host."
    >
      <form className="flex flex-col gap-4" onSubmit={onSubmit}>
        <Field
          label="Einladung oder ID"
          description="Den ganzen Text einfügen genügt."
          error={formError}
          input={(wiring) => <Input {...wiring} name="invite" defaultValue={draft} autoComplete="off" spellCheck={false} required />}
        />
        <Field
          label="Passwort"
          description="Beim ersten Mal nötig, danach nicht mehr."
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
