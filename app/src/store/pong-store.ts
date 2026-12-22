import { pongEnabled, setPongEnabled } from "../requests/pong";
import { createPreferenceStore } from "./preference-store";

export const usePongStore = createPreferenceStore(pongEnabled, setPongEnabled);
