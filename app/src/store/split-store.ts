// Das Standbild bleibt lokal. Jede Freigabe des ganzen Bildes gilt nur für die gewählten Gast-IDs.
import { create } from "zustand";
import { couchPreview, type CouchPreview, type SplitLayout } from "../requests/couch";
import { useCouchStore } from "./couch-store";
import { useStreamStore } from "./stream-store";
import { useHostStore } from "./host-store";
import { useSelfInviteStore } from "./self-invite-store";
import {
  completeRegions,
  needsRegion,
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
  loading: false,
  preview: null,
  error: null,
  active: -1,
  regions: [],
  pixelDraft: null,
  drag: null,
};

function isSelected(selection: Selection) {
  const { dialog, addStep } = useHostStore.getState();
  const current = useCouchStore.getState().selectedWindow();
  return dialog === "add-server" && addStep === "window" && current?.windowId === selection.windowId && current.title === selection.title;
}

function guestsReady(guests: string[]) {
  return splitGuestsReady(useHostStore.getState().status, guests, useSelfInviteStore.getState().id);
}

export const useSplitStore = create<SplitState>()((set, get) => {
  function assignGuests(guests: string[]) {
    // Beim Wechsel oder Entfernen eines Gasts erlischt dessen Freigabe.
    set({ guests, fullGuests: get().fullGuests.filter((id) => guests.includes(id)), error: null });
  }

  function mark(region: Region) {
    const views = get();
    const { preview, regions, active } = views;
    if (!preview || !needsRegion(views, active)) return;
    const error = regionProblem(preview, regions, active, region);
    if (error) {
      set({ drag: null, error });
      return;
    }
    const next = regions.map((item, i) => (i === active ? region : item));
    const missing = next.findIndex((area, i) => !area && needsRegion(views, i));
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
      if (id && (guests.includes(id) || !guestsReady([id]))) return;
      assignGuests(guests.map((guest, i) => (i === seat ? id : guest)));
    },
    setFullGuests: (ids, enabled) => {
      const { guests, fullGuests, loading, preview } = get();
      if (loading || preview || !ids.length || ids.some((id) => !id || !guests.includes(id))) return;
      if (enabled && !guestsReady(ids)) return;
      set({ fullGuests: guests.filter((id) => (ids.includes(id) ? enabled : fullGuests.includes(id))) });
    },
    capture: async () => {
      const views = get();
      const { selection, loading, preview, guests } = views;
      if (!selection || loading || preview || !isSelected(selection) || !guestsReady(guests)) return false;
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
      const active = guests.findIndex((_, i) => needsRegion(views, i));
      const presets: Preset[] = guests.length === 1 ? ["vertical", "horizontal"] : ["grid", "vertical", "horizontal"];
      const regions =
        active < 0 ? null : presets.map((type) => presetRegions(image, views, type)).find((areas) => completeRegions(image, views, areas));
      set({
        preview: image,
        loading: false,
        regions: regions ?? guests.map(() => null),
        active,
      });
      return true;
    },
    back: (error) => set({ preview: null, regions: [], active: -1, drag: null, pixelDraft: null, error: error ?? null }),
    preset: (type) => {
      const views = get();
      const { preview, guests } = views;
      if (!preview || views.active < 0) return;
      const next = type ? presetRegions(preview, views, type) : guests.map(() => null);
      if (type && !completeRegions(preview, views, next)) {
        set({ error: "Für diese Aufteilung ist das Spielfenster zu klein." });
        return;
      }
      set({ regions: next, active: guests.findIndex((_, i) => needsRegion(views, i)), error: null, drag: null, pixelDraft: null });
    },
    choose: (active) => {
      if (get().preview && needsRegion(get(), active)) set({ active, drag: null, pixelDraft: null, error: null });
    },
    draw: (id, origin) => {
      const views = get();
      if (views.preview && !views.drag && needsRegion(views, views.active))
        set({ drag: { id, origin, region: rectangle(origin, origin) }, pixelDraft: null, error: null });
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
      if (!needsRegion(get(), active)) return;
      const fields = pixelDraft ?? regions[active]?.map(String) ?? ["", "", "", ""];
      set({ pixelDraft: fields.with(index, value), error: null });
    },
    start: async (confirm) => {
      const current = get();
      const { selection, preview, regions, guests, fullGuests, drag, error } = current;
      if (
        !selection ||
        !preview ||
        current.pixelDraft ||
        drag ||
        error ||
        !isSelected(selection) ||
        !completeRegions(preview, current, regions)
      )
        return false;
      if (!guestsReady(guests)) return false;
      const { shareAudio } = useCouchStore.getState();
      const stream = useStreamStore.getState();
      const { resolution, fps } = stream.settings;
      if (
        stream.busy ||
        !(await confirm(selection.title, guests, fullGuests)) ||
        shareAudio !== useCouchStore.getState().shareAudio ||
        stream !== useStreamStore.getState() ||
        get() !== current ||
        !isSelected(selection)
      )
        return false;
      const layout: SplitLayout = {
        width: preview.width,
        height: preview.height,
        regions,
        guests,
        ...(fullGuests.length > 0 && { full_guests: fullGuests }),
      };
      const started = await useHostStore.getState().startSplit(selection.windowId, layout, shareAudio, resolution, fps);
      if (started && get().selection === selection) set(empty);
      return started;
    },
  };
});
