import { Gamepad2 } from "lucide-react";

import factory from "./games/factory.svg";
import gear from "./games/gear.svg";
import hills from "./games/hills.svg";
import island from "./games/island.svg";
import shelter from "./games/shelter.svg";
import ship from "./games/ship.svg";
import { Icon } from "./icon";

// Ausschließlich lokale Illustrationen. Profilnamen aus dem Netz sind keine Dateipfade.
const artwork = new Map([
  ["satisfactory", factory],
  ["minecraft", hills],
  ["factorio", gear],
  ["valheim", ship],
  ["terraria", island],
  ["zomboid", shelter],
]);

export function GameIcon({ profileId, size = 40 }: { profileId: string; size?: number }) {
  const image = artwork.get(profileId);
  if (image) return <img alt="" src={image} width={size} height={size} className="shrink-0 rounded-sm" draggable={false} />;
  return (
    <span
      className="flex shrink-0 items-center justify-center rounded-sm bg-surface-strong text-muted"
      style={{ width: size, height: size }}
    >
      <Icon icon={Gamepad2} size={size * 0.6} />
    </span>
  );
}
