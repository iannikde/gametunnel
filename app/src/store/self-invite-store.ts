import { create } from "zustand";
import { selfInviteId, setSelfInviteEnabled } from "../requests/self-invite";
import type { PreferenceState } from "./preference-store";

// Die Gast-ID gilt nur in dieser App-Sitzung und bleibt von der Freundesliste getrennt.
export const useSelfInviteStore = create<PreferenceState & { id: string | null }>()((set, get) => {
  async function update(enabled?: boolean) {
    if (get().busy) return false;
    set({ busy: true, error: null });
    const [id, error] = await (enabled === undefined ? selfInviteId() : setSelfInviteEnabled(enabled));
    if (error) {
      set({ busy: false, error: error.message });
      return false;
    }
    set({ id, enabled: !!id, busy: false });
    return true;
  }
  return { id: null, enabled: false, busy: false, error: null, load: () => update(), change: update };
});
