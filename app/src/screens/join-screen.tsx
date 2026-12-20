// Reiter „Mitspielen“: Hosts mit ihren Servern und Adressen zum Kopieren.
import { Plus } from "lucide-react";

import { useAppStore } from "../store/app-store";
import { useConfirm } from "../store/confirm-store";
import { useFriendStore } from "../store/friend-store";
import { Button } from "../ui/button";
import { EmptyState } from "../ui/empty-state";
import { Icon } from "../ui/icon";
import { Section } from "../ui/section";
import { AddHostDialog } from "./add-host-dialog";
import { HostCard } from "./host-card";

export function JoinScreen() {
  const status = useFriendStore((s) => s.status);
  const passwordErrors = useFriendStore((s) => s.passwordErrors);
  const busy = useFriendStore((s) => s.busy);
  const openAdd = useFriendStore((s) => s.openAdd);
  const submitPassword = useFriendStore((s) => s.submitPassword);
  const removeHost = useFriendStore((s) => s.removeHost);
  const copied = useAppStore((s) => s.copied);
  const copy = useAppStore((s) => s.copy);
  const confirm = useConfirm();

  if (!status) return null;

  async function askRemove(id: string, name: string) {
    const ok = await confirm({
      title: `${name} entfernen?`,
      description: "Die Server verschwinden aus der Liste. Zum Wiederkommen brauchst du die Einladung, eventuell auch das Passwort.",
      confirmLabel: "Entfernen",
      tone: "danger",
    });
    if (ok) await removeHost(id);
  }

  return (
    <div className="flex flex-col gap-6">
      <Section
        title="Hosts"
        action={
          <Button variant="action" onClick={() => openAdd()}>
            <Icon icon={Plus} size={16} />
            Host hinzufügen
          </Button>
        }
      >
        {status.hosts.length === 0 ? (
          <EmptyState title="Noch keinem Host beigetreten">Lass dir vom Host die Einladung und das Passwort geben.</EmptyState>
        ) : (
          status.hosts.map((host) => (
            <HostCard
              key={host.id}
              host={host}
              copiedKey={copied}
              passwordError={passwordErrors[host.id] ?? null}
              busy={busy}
              onCopy={(server) => void copy(`${host.id}/${server.id}`, server.address)}
              onSubmitPassword={(password) => void submitPassword(host.id, password)}
              onRemove={() => void askRemove(host.id, host.name)}
            />
          ))
        )}
      </Section>
      <p className="px-1 text-xs text-muted">Adresse kopieren und im Spiel einfügen. Wo genau, steht unter jedem Server.</p>
      <AddHostDialog />
    </div>
  );
}
