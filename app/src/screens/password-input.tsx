import { Eye, EyeOff } from "lucide-react";
import { useEffect } from "react";

import { usePasswordStore } from "../store/password-store";
import { Button } from "../ui/button";
import type { FieldWiring } from "../ui/field";
import { Icon } from "../ui/icon";
import { Input } from "../ui/input";

interface PasswordInputProps extends FieldWiring {
  autoComplete: "new-password" | "current-password";
  name?: "password" | "repeat";
  autoFocus?: boolean;
  pattern?: string;
  title?: string;
  disabled?: boolean;
  required?: boolean;
}

export function PasswordInput({ id, name = "password", ...props }: PasswordInputProps) {
  const visible = usePasswordStore((s) => s.visibleId === id);
  const toggle = usePasswordStore((s) => s.toggle);
  const hide = usePasswordStore((s) => s.hide);

  useEffect(() => {
    if (!visible) return;
    const mask = () => hide(id);
    window.addEventListener("blur", mask);
    document.addEventListener("visibilitychange", mask);
    window.addEventListener("submit", mask, true);
    return () => {
      window.removeEventListener("blur", mask);
      document.removeEventListener("visibilitychange", mask);
      window.removeEventListener("submit", mask, true);
      mask();
    };
  }, [visible, id, hide]);

  return (
    <div className="relative">
      <Input
        {...props}
        id={id}
        name={name}
        type={visible ? "text" : "password"}
        spellCheck={false}
        autoCapitalize="none"
        autoCorrect="off"
        className="pr-12 user-invalid:border-danger [&::-ms-reveal]:hidden"
      />
      <Button
        variant="ghost"
        size="icon"
        className="absolute inset-y-0 right-0"
        aria-label="Passwort anzeigen"
        aria-controls={id}
        aria-pressed={visible}
        disabled={props.disabled}
        onClick={() => toggle(id)}
      >
        <Icon icon={visible ? EyeOff : Eye} />
      </Button>
    </div>
  );
}
