import { Eraser } from "lucide-react";
import { type FormEvent, type KeyboardEvent, type PointerEvent } from "react";

import type { CouchPreview } from "../requests/couch";
import { MIN_EDGE, regionProblem, type Region } from "../store/split-layout";
import { useSplitStore } from "../store/split-store";
import { Button } from "../ui/button";
import { cx } from "../ui/cx";
import { Field } from "../ui/field";
import { Icon } from "../ui/icon";
import { Input } from "../ui/input";

type EditorProps = { preview: CouchPreview; names: (string | null)[]; busy: boolean };

export function SplitEditor({ preview, names, busy }: EditorProps) {
  const regions = useSplitStore((s) => s.regions);
  const preset = useSplitStore((s) => s.preset);
  const choose = useSplitStore((s) => s.choose);
  const active = useSplitStore((s) => s.active);
  const error = useSplitStore((s) => s.error);
  const pending = useSplitStore((s) => !!s.pixelDraft);
  const current = regions[active];
  return (
    <>
      <div className="flex items-center gap-1">
        <Button className="flex-1 px-2" disabled={busy} onClick={() => preset("vertical")}>
          Vertikal
        </Button>
        <Button className="flex-1 px-2" disabled={busy} onClick={() => preset("horizontal")}>
          Horizontal
        </Button>
        {names.length > 1 && (
          <Button className="flex-1 px-2" disabled={busy} onClick={() => preset("grid")}>
            Raster
          </Button>
        )}
        <Button size="icon" aria-label="Alle Bereiche löschen" title="Alle Bereiche löschen" disabled={busy} onClick={() => preset(null)}>
          <Icon icon={Eraser} />
        </Button>
      </div>
      <Preview preview={preview} names={names} busy={busy} />
      <fieldset className="min-w-0">
        <legend className="sr-only">Ausschnitt für einen Gast wählen</legend>
        <div className="flex gap-1">
          {names.map(
            (name, i) =>
              name !== null && (
                <Button
                  key={i}
                  className="min-w-0 flex-1 px-1"
                  size="icon"
                  disabled={busy}
                  variant={active === i ? "action" : "secondary"}
                  aria-label={`Platz ${i + 2} · ${name}${regions[i] ? "" : ", noch nicht markiert"}`}
                  aria-pressed={i === active}
                  onClick={() => choose(i)}
                >
                  <span className="truncate">
                    {i + 2} · {name}
                  </span>
                </Button>
              ),
          )}
        </div>
      </fieldset>
      <p role="status" className={cx("text-sm", error ? "text-danger" : "text-muted")}>
        {error ??
          (pending
            ? "Übernimm deine Pixelwerte, bevor du fortfährst."
            : current
              ? `Prüfe den Ausschnitt für Platz ${active + 2} oder ziehe einen neuen Rahmen. Dein Spielbild bleibt unverändert.`
              : `Markiere Platz ${active + 2}. Ziehe dafür einen Rahmen im Bild.`)}
        {current && !error && (
          <span className="sr-only">
            {" "}
            {names[active]} · {current[2]} × {current[3]} Pixel ab {current[0]}, {current[1]}.
          </span>
        )}
      </p>
      <details>
        <summary className="py-2 text-sm">Mit Tastatur oder pixelgenau anpassen</summary>
        <p className="text-xs text-muted">
          Pfeiltasten im Bild verschieben den Bereich. Mit Umschalt und Pfeiltaste änderst du die Größe. Bildgröße {preview.width} ×{" "}
          {preview.height} Pixel.
        </p>
        <PixelForm current={current ?? null} busy={busy} />
      </details>
    </>
  );
}

function Preview({ preview, names, busy }: EditorProps) {
  const regions = useSplitStore((s) => s.regions);
  const active = useSplitStore((s) => s.active);
  const drag = useSplitStore((s) => s.drag);
  const draw = useSplitStore((s) => s.draw);
  const move = useSplitStore((s) => s.move);
  const end = useSplitStore((s) => s.end);
  const mark = useSplitStore((s) => s.mark);
  const back = useSplitStore((s) => s.back);
  const { width, height } = preview;

  function point(event: PointerEvent<HTMLButtonElement>) {
    const rect = event.currentTarget.getBoundingClientRect();
    return {
      x: Math.round(width * Math.max(0, Math.min(1, (event.clientX - rect.left) / rect.width))),
      y: Math.round(height * Math.max(0, Math.min(1, (event.clientY - rect.top) / rect.height))),
    };
  }
  function onKey(event: KeyboardEvent<HTMLButtonElement>) {
    const current = regions[active];
    if (!current || drag) return;
    const dx = event.key === "ArrowLeft" ? -1 : event.key === "ArrowRight" ? 1 : 0;
    const dy = event.key === "ArrowUp" ? -1 : event.key === "ArrowDown" ? 1 : 0;
    if (!dx && !dy) return;
    event.preventDefault();
    const [x, y, w, h] = current;
    mark(event.shiftKey ? [x, y, w + dx, h + dy] : [x + dx, y + dy, w, h]);
  }

  return (
    <button
      type="button"
      className="relative block max-w-full shrink-0 cursor-crosshair touch-none self-center overflow-hidden rounded-sm select-none"
      disabled={busy}
      aria-label={`Standbild. Platz ${active + 2} · ${names[active]}. Mit Pfeiltasten verschieben oder mit Umschalt und Pfeiltasten vergrößern oder verkleinern.`}
      onKeyDown={onKey}
      onPointerDown={(event) => {
        if (!event.isPrimary || event.button !== 0 || drag) return;
        event.currentTarget.setPointerCapture(event.pointerId);
        draw(event.pointerId, point(event));
      }}
      onPointerMove={(event) => {
        if (event.currentTarget.hasPointerCapture(event.pointerId)) move(event.pointerId, point(event));
      }}
      onPointerUp={(event) => end(event.pointerId, point(event))}
      onLostPointerCapture={(event) => end(event.pointerId)}
      onPointerCancel={(event) => end(event.pointerId)}
    >
      <img
        alt=""
        className="pointer-events-none block max-h-52 max-w-full"
        src={preview.image}
        draggable={false}
        onError={() => back("Das Standbild ist unlesbar. Erstelle eine neue Vorschau.")}
      />
      {regions.map((saved, i) => {
        const selected = i === active;
        const region = selected && drag ? drag.region : saved;
        if (!region) return null;
        const [x, y, w, h] = region;
        const invalid = selected && !!drag && !!regionProblem(preview, regions, i, region);
        return (
          <span
            key={i}
            aria-hidden
            className={cx(
              "pointer-events-none absolute flex items-center justify-center border-2",
              !selected ? "border-surface bg-overlay" : invalid ? "border-danger" : "border-success",
            )}
            style={{
              left: `${(100 * x) / width}%`,
              top: `${(100 * y) / height}%`,
              width: `${(100 * w) / width}%`,
              height: `${(100 * h) / height}%`,
            }}
          >
            <span
              className={cx(
                "flex size-6 shrink-0 items-center justify-center rounded-full text-sm font-semibold",
                !selected
                  ? "bg-surface text-foreground"
                  : invalid
                    ? "bg-danger text-danger-foreground"
                    : "bg-success text-success-foreground",
              )}
            >
              {i + 2}
            </span>
          </span>
        );
      })}
    </button>
  );
}

const FIELDS = ["Links", "Oben", "Breite", "Höhe"];
function PixelForm({ current, busy }: { current: Region | null; busy: boolean }) {
  const mark = useSplitStore((s) => s.mark);
  const draft = useSplitStore((s) => s.pixelDraft);
  const edit = useSplitStore((s) => s.editPixel);
  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const values = new FormData(event.currentTarget);
    mark([Number(values.get("0")), Number(values.get("1")), Number(values.get("2")), Number(values.get("3"))]);
  }
  return (
    <form className="mt-2 flex flex-col gap-2" onSubmit={submit}>
      <div className="flex gap-2">
        {FIELDS.map((field, i) => (
          <div key={field} className="min-w-0 flex-1">
            <Field
              label={field}
              input={(wiring) => (
                <Input
                  {...wiring}
                  required
                  type="number"
                  disabled={busy}
                  name={String(i)}
                  min={i < 2 ? 0 : MIN_EDGE}
                  value={draft?.[i] ?? current?.[i] ?? ""}
                  onChange={(event) => edit(i, event.target.value)}
                  className="px-2"
                />
              )}
            />
          </div>
        ))}
      </div>
      <Button disabled={busy} type="submit">
        Bereich übernehmen
      </Button>
    </form>
  );
}
