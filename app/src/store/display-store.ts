import { setShowPeerVersions, showPeerVersions } from "../requests/display";
import { createPreferenceStore } from "./preference-store";

export const useDisplayStore = createPreferenceStore(showPeerVersions, setShowPeerVersions);
