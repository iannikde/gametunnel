import type { StreamFps, StreamResolution } from "../requests/couch";
import { useStreamStore, type StreamProfile } from "../store/stream-store";
import { Field } from "../ui/field";

const profileLabels: Record<StreamProfile, string> = {
  auto: "Automatisch",
  saver: "Datensparend · 540p · 30 FPS",
  balanced: "Ausgeglichen · 720p · 60 FPS",
  quality: "Hohe Qualität · 1080p · 60 FPS",
  custom: "Benutzerdefiniert",
};

const resolutionLabels: Record<StreamResolution, string> = {
  p1080: "1080p · Full HD",
  p720: "720p · HD",
  p540: "540p",
  p360: "360p",
  auto: "Automatisch",
};

const fpsLabels: Record<StreamFps, string> = { auto: "Automatisch", "15": "15 FPS", "30": "30 FPS", "60": "60 FPS" };

function StreamSelect<T extends string>({
  name,
  label,
  description,
  value,
  options,
  disabled,
  onChange,
}: {
  name: string;
  label: string;
  description?: string;
  value: T;
  options: Record<T, string>;
  disabled: boolean;
  onChange: (value: T) => void;
}) {
  return (
    <Field
      label={label}
      description={description}
      input={(wiring) => (
        <select
          {...wiring}
          name={name}
          disabled={disabled}
          value={value}
          className="h-11 w-full min-w-0 rounded-sm border border-border-control bg-surface px-3 text-sm"
          onChange={(event) => onChange(event.target.value as T)}
        >
          {Object.keys(options).map((key) => (
            <option key={key} value={key}>
              {options[key as T]}
            </option>
          ))}
        </select>
      )}
    />
  );
}

interface StreamProps {
  gameId?: string;
  disabled: boolean;
}

export function FpsSelect({ gameId, disabled }: StreamProps) {
  const fps = useStreamStore((s) => s.settings.fps);
  const customize = useStreamStore((s) => s.customize);
  return (
    <StreamSelect
      name="fps"
      label="Max. Bildrate"
      value={fps}
      options={fpsLabels}
      disabled={disabled}
      onChange={(fps) => void customize(gameId ?? null, { fps })}
    />
  );
}

export function StreamError() {
  const error = useStreamStore((s) => s.error);
  return error ? (
    <p role="alert" className="text-sm text-danger">
      {error}
    </p>
  ) : null;
}

export function StreamSettings({ gameId, disabled }: StreamProps) {
  const profile = useStreamStore((s) => s.profile);
  const resolution = useStreamStore((s) => s.settings.resolution);
  const choose = useStreamStore((s) => s.choose);
  const customize = useStreamStore((s) => s.customize);

  return (
    <div className="flex flex-col gap-2">
      <StreamSelect
        name="profile"
        label="Streamqualität"
        value={profile}
        options={profileLabels}
        disabled={disabled}
        description={profile === "auto" ? "Auflösung und Bildrate passen sich je Gast an." : undefined}
        onChange={(profile) => void choose(gameId ?? null, profile)}
      />
      {profile === "custom" && (
        <div className="flex items-end gap-3">
          <div className="min-w-0 flex-1">
            <StreamSelect
              name="resolution"
              label="Auflösung"
              value={resolution}
              options={resolutionLabels}
              disabled={disabled}
              onChange={(resolution) => void customize(gameId ?? null, { resolution })}
            />
          </div>
          <FpsSelect gameId={gameId} disabled={disabled} />
        </div>
      )}
      <StreamError />
    </div>
  );
}
