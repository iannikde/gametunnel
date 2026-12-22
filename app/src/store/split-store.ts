// Das Standbild bleibt lokal. Jede Freigabe des ganzen Bildes gilt nur für die gewählten Gast-IDs.
import { create } from "zustand";
import { couchPreview, type CouchPreview, type SplitLayout } from "../requests/couch";
import { useCouchStore } from "./couch-store";
import { useHostStore } from "./host-store";
import {
  completeRegions,
  eligibleGuest,
  presetRegions,
  rectangle,
  regionProblem,
  splitGuestsReady,
  type Point,
  type Preset,
  type Region,
} from "./split-layout";

type Selection = { windowId: string; title: string };
type Drag = { id: number; origin: Point; region: Region };
interface SplitState {
  selection: Selection | null;
  guests: string[];
  fullGuests: string[];
  hostView: boolean;
  loading: boolean;
  preview: CouchPreview | null;
  error: string | null;
  active: number;
  regions: (Region | null)[];
  pixelDraft: string[] | null;
  drag: Drag | null;
  begin: () => void;
  reset: () => void;
  changeSeats: (count: number) => void;
  assign: (seat: number, id: string) => void;
  setFullGuests: (ids: string[], enabled: boolean) => void;
  setHostView: (enabled: boolean) => void;
  capture: () => Promise<boolean>;
  back: (error?: string) => void;
  preset: (type: Preset | null) => void;
  choose: (index: number) => void;
  draw: (id: number, point: Point) => void;
  move: (id: number, point: Point) => void;
  end: (id: number, point?: Point) => void;
  mark: (region: Region) => void;
  editPixel: (index: number, value: string) => void;
  start: (confirm: (title: string, guests: string[], fullGuests: string[]) => Promise<boolean>) => Promise<boolean>;
}

const empty = {
  selection: null,
  guests: [""],
  fullGuests: [],
  hostView: true,
  loading: false,
  preview: null,
  error: null,
  active: 0,
  regions: [],
  pixelDraft: null,
  drag: null,
};

function isSelected(selection: Selection) {
  const { dialog, addStep } = useHostStore.getState();
  const current = useCouchStore.getState().selectedWindow();
  return dialog === "add-server" && addStep === "window" && current?.windowId === selection.windowId && current.title === selection.title;
}

export const useSplitStore = create<SplitState>()((set, get) => {
  function assignGuests(guests: string[]) {
    // Beim Wechsel oder Entfernen eines Gasts erlischt dessen Freigabe.
    set({ guests, fullGuests: get().fullGuests.filter((id) => guests.includes(id)), error: null });
  }

  function mark(region: Region) {
    const { preview, regions, active } = get();
    if (!preview) return;
    const error = regionProblem(preview, regions, active, region);
    if (error) {
      set({ drag: null, error });
      return;
    }
    const next = regions.map((item, i) => (i === active ? region : item));
    const missing = next.indexOf(null);
    set({ regions: next, drag: null, pixelDraft: null, error: null, active: missing < 0 ? active : missing });
  }
  return {
    ...empty,
    begin: () => {
      const selection = useCouchStore.getState().selectedWindow();
      if (selection) set({ ...empty, selection });
    },
    reset: () => set(empty),
    changeSeats: (count) => {
      if (!Number.isInteger(count) || count < 2 || count > 4 || get().preview || get().loading) return;
      assignGuests(Array.from({ length: count - 1 }, (_, i) => get().guests[i] ?? ""));
    },
    assign: (seat, id) => {
      const { guests, preview, loading } = get();
      if (loading || preview || seat < 0 || seat >= guests.length) return;
      const host = useHostStore.getState().status;
      if (id && (guests.includes(id) || id === host?.host_id || !host?.friends.some((friend) => friend.id === id && eligibleGuest(friend))))
        return;
      assignGuests(guests.map((guest, i) => (i === seat ? id : guest)));
    },
    setFullGuests: (ids, enabled) => {
      const { guests, fullGuests, loading, preview } = get();
      if (loading || preview || !ids.length || ids.some((id) => !id || !guests.includes(id))) return;
      if (enabled && !splitGuestsReady(useHostStore.getState().status, ids)) return;
      set({ fullGuests: guests.filter((id) => (ids.includes(id) ? enabled : fullGuests.includes(id))) });
    },
    setHostView: (hostView) => {
      if (!get().loading && !get().preview) set({ hostView });
    },
    capture: async () => {
      const { selection, loading, preview, guests, fullGuests, hostView } = get();
      if (!selection || loading || preview || !isSelected(selection) || !splitGuestsReady(useHostStore.getState().status, guests))
        return false;
      set({ loading: true, error: null });
      const [image, error] = await couchPreview(selection.windowId);
      if (get().selection !== selection || !isSelected(selection)) return false;
      if (
        !image?.image.startsWith("data:image/jpeg;base64,") ||
        !Number.isInteger(image.width) ||
        !Number.isInteger(image.height) ||
        image.width <= 0 ||
        image.height <= 0
      ) {
        set({ loading: false, error: error?.message ?? "Vorschau fehlt. Lass das Spielfenster sichtbar und versuche es erneut." });
        return false;
      }
      const count = guests.length + 1;
      const presets: Preset[] = count === 2 ? ["vertical", "horizontal"] : ["grid", "vertical", "horizontal"];
      const regions = presets.map((type) => presetRegions(image, count, type)).find((areas) => completeRegions(image, areas));
      if (!regions && !hostView && fullGuests.length === guests.length) {
        set({ loading: false, error: "Vergrößere das Spielfenster und erstelle eine neue Vorschau." });
        return false;
      }
      set({
        preview: image,
        loading: false,
        regions: regions ?? Array<null>(count).fill(null),
        active: 0,
      });
      return true;
    },
    back: (error) => set({ preview: null, regions: [], active: 0, drag: null, pixelDraft: null, error: error ?? null }),
    preset: (type) => {
      const { preview, regions } = get();
      if (!preview) return;
      const next = type ? presetRegions(preview, regions.length, type) : regions.map(() => null);
      if (type && !completeRegions(preview, next)) {
        set({ error: "Für diese Aufteilung ist das Spielfenster zu klein." });
        return;
      }
      set({ regions: next, active: 0, error: null, drag: null, pixelDraft: null });
    },
    choose: (active) => {
      if (active >= 0 && active < get().regions.length) set({ active, drag: null, pixelDraft: null, error: null });
    },
    draw: (id, origin) => {
      if (get().preview && !get().drag) set({ drag: { id, origin, region: rectangle(origin, origin) }, pixelDraft: null, error: null });
    },
    move: (id, point) => {
      const { drag } = get();
      if (drag?.id === id) set({ drag: { ...drag, region: rectangle(drag.origin, point) } });
    },
    end: (id, point) => {
      const { drag } = get();
      if (drag?.id !== id) return;
      if (point) mark(rectangle(drag.origin, point));
      else set({ drag: null });
    },
    mark,
    editPixel: (index, value) => {
      const { pixelDraft, regions, active } = get();
      const fields = pixelDraft ?? regions[active]?.map(String) ?? ["", "", "", ""];
      set({ pixelDraft: fields.with(index, value), error: null });
    },
    start: async (confirm) => {
      const current = get();
      const { selection, preview, regions, guests, fullGuests, hostView, drag, error } = current;
      if (
        !selection ||
        !preview ||
        current.pixelDraft ||
        drag ||
        error ||
        !isSelected(selection) ||
        !completeRegions(preview, regions) ||
        regions.length !== guests.length + 1 ||
        fullGuests.some((id) => !guests.includes(id)) ||
        new Set(fullGuests).size !== fullGuests.length
      )
        return false;
      if (!splitGuestsReady(useHostStore.getState().status, guests)) return false;
      const { shareAudio, resolution } = useCouchStore.getState();
      if (
        !(await confirm(selection.title, guests, fullGuests)) ||
        shareAudio !== useCouchStore.getState().shareAudio ||
        resolution !== useCouchStore.getState().resolution ||
        get() !== current ||
        !isSelected(selection)
      )
        return false;
      const layout: SplitLayout = {
        width: preview.width,
        height: preview.height,
        regions,
        guests,
        host_view: hostView,
        ...(fullGuests.length > 0 && { full_guests: fullGuests }),
      };
      const started = await useHostStore.getState().startSplit(selection.windowId, layout, shareAudio, resolution);
      if (started && get().selection === selection) set(empty);
      return started;
    },
  };
});
