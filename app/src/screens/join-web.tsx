import { Globe } from "lucide-react";

import type { HostView } from "../requests/friend";
import { useAppStore } from "../store/app-store";
import { useChatStore } from "../store/chat-store";
import { useConfirmStore } from "../store/confirm-store";
import { useFriendStore } from "../store/friend-store";
import { sameTarget, useHttpsStore } from "../store/https-store";
import { useHostStore } from "../store/host-store";
import { useUpdateStore } from "../store/update-store";
import { Button } from "../ui/button";
import { Icon } from "../ui/icon";
import { Item, ItemGroup } from "../ui/item";
import { Dialog, DialogActions } from "../ui/motion/dialog";
import { OpenError, PlayButton } from "./browser-play";
import { displayName } from "./format";

export function InvitedGames({ host }: { host: HostView }) {
  return (
    <ItemGroup label="Eingeladene Spiele">
      {host.web_invites.map((game) => {
        const invite = { hostId: host.id, inviteId: game.id };
        return (
          <Item
            key={game.id}
            leading={<Icon icon={Globe} />}
            title={game.name}
            description="Im Browser · HTTPS"
            trailing={<PlayButton target={invite} label={`${game.name} im Browser öffnen`} />}
          >
            <OpenError target={invite} />
          </Item>
        );
      })}
    </ItemGroup>
  );
}

/** Einladungen warten, bis laufende Eingaben oder Updates abgeschlossen sind. */
export function WebInvitation() {
  const status = useFriendStore((s) => s.status);
  const invite = useFriendStore((s) => s.invitations[0]);
  const acknowledge = useFriendStore((s) => s.acknowledge);
  const adding = useFriendStore((s) => s.addOpen);
  const chatting = useChatStore((s) => !!s.peer);
  const settings = useAppStore((s) => s.settingsOpen);
  const hostDialog = useHostStore((s) => s.dialog);
  const confirming = useConfirmStore((s) => s.pending !== null);
  const updating = useUpdateStore((s) => s.phase === "confirming" || s.phase === "installing");
  const busy = useHttpsStore((s) => s.busy);
  const opening = useHttpsStore((s) => s.opening);
  const dismissError = useHttpsStore((s) => s.dismissError);

  if (
    !invite ||
    !status ||
    adding ||
    chatting ||
    settings ||
    hostDialog ||
    updating ||
    ((confirming || busy) && !sameTarget(opening, invite))
  )
    return null;
  const host = status.hosts.find((h) => h.id === invite.hostId);
  const game = host?.web_invites.find((item) => item.id === invite.inviteId);
  if (!host || !game) return null;

  function later() {
    if (busy || !invite) return;
    dismissError();
    acknowledge(invite);
  }

  return (
    <Dialog
      key={game.id}
      open
      onOpenChange={(value) => !value && later()}
      title={`${displayName(host, status.hosts)} lädt dich ein`}
      description="Das Spiel öffnet sich im Browser. Nimm nur an, wenn du dieser Person vertraust. Zum späteren Öffnen wählst du die Person unter „Mitspielen“ aus."
    >
      <div className="flex items-center gap-3 rounded-md bg-surface-muted p-4">
        <Icon icon={Globe} />
        <div>
          <p className="font-medium">{game.name}</p>
          <p className="text-sm text-muted">Im Browser · HTTPS</p>
        </div>
      </div>
      <OpenError target={invite} />
      <DialogActions>
        <Button onClick={later} disabled={busy}>
          Später
        </Button>
        <PlayButton target={invite} label={`Annehmen und „${game.name}“ im Browser öffnen`} primary />
      </DialogActions>
    </Dialog>
  );
}
