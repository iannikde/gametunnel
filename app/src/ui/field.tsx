import { useId, type ReactNode } from "react";

/** Verdrahtung der Eingabe mit Beschriftung, Beschreibung und Fehler. */
export interface FieldWiring {
  id: string;
  "aria-describedby"?: string;
  "aria-invalid"?: boolean;
}

interface FieldProps {
  label: string;
  description?: ReactNode;
  error?: string | null;
  input: (wiring: FieldWiring) => ReactNode;
}

export function Field({ label, description, error, input }: FieldProps) {
  const id = useId();
  const descriptionId = `${id}-beschreibung`;
  const errorId = `${id}-fehler`;
  const describedBy = [description ? descriptionId : null, error ? errorId : null].filter(Boolean).join(" ") || undefined;
  return (
    <div className="flex flex-col gap-1.5">
      <label htmlFor={id} className="text-sm font-medium">
        {label}
      </label>
      {input({ id, "aria-describedby": describedBy, "aria-invalid": error ? true : undefined })}
      {description && (
        <p id={descriptionId} className="text-xs text-muted">
          {description}
        </p>
      )}
      {error && (
        <p id={errorId} role="alert" className="text-xs text-danger">
          {error}
        </p>
      )}
    </div>
  );
}
