// Zeigt die offene Rückfrage aus dem Confirm-Store an. Einmal im AppShell.
import { useConfirmStore } from "../store/confirm-store";
import { AlertDialog } from "../ui/motion/alert-dialog";

export function ConfirmHost() {
  const pending = useConfirmStore((s) => s.pending);
  const answer = useConfirmStore((s) => s.answer);
  return (
    <AlertDialog
      open={pending !== null}
      title={pending?.title ?? ""}
      description={pending?.description ?? ""}
      confirmLabel={pending?.confirmLabel ?? "OK"}
      tone={pending?.tone}
      onAnswer={answer}
    />
  );
}
