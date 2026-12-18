import type { ReactNode } from "react";
import { Button } from "./ui/button";

// Some MCP hosts allow scripts but block HTML form submission before
// onSubmit fires. Use the same local action for a click and a deliberate
// Enter, leaving IME composition and the button's own keyboard events alone.
export function FieldAction({
  children,
  label,
  icon,
  disabled,
  onConfirm,
  className,
}: {
  children: ReactNode;
  label: string;
  icon?: ReactNode;
  disabled: boolean;
  onConfirm: () => void;
  className: string;
}) {
  return (
    <div
      role="group"
      aria-label={label}
      className={className}
      onKeyDown={(e) => {
        if (
          !(e.target instanceof HTMLInputElement) ||
          e.key !== "Enter" ||
          e.nativeEvent.isComposing ||
          e.defaultPrevented
        )
          return;
        e.preventDefault();
        if (!e.repeat && !disabled && e.target.reportValidity()) onConfirm();
      }}
    >
      {children}
      <Button type="button" disabled={disabled} className="w-full" onClick={onConfirm}>
        {label}
        {icon}
      </Button>
    </div>
  );
}
