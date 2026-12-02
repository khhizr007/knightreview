// Small building blocks of the mobile screens: the top bar, bottom sheets, switches, a spinner.
import { useEffect, useState, type ReactNode } from "react";
import { MIcons } from "./icons";
import { useBackHandler } from "./nav";

export function TopBar({
  title,
  onBack,
  end,
  start,
}: {
  title: ReactNode;
  onBack?: () => void;
  /** Buttons on the right. */
  end?: ReactNode;
  /** Replaces the back arrow (the game list's logo). */
  start?: ReactNode;
}) {
  return (
    <header className="m-topbar">
      {start ??
        (onBack ? (
          <button type="button" className="m-iconbtn" onClick={onBack} aria-label="Back">
            {MIcons.back}
          </button>
        ) : (
          <span className="m-topbar__pad" />
        ))}
      <h1 className="m-topbar__title">{title}</h1>
      <div className="m-topbar__end">{end}</div>
    </header>
  );
}

export function IconButton({ label, onClick, children, pressed }: { label: string; onClick: () => void; children: ReactNode; pressed?: boolean }) {
  return (
    <button type="button" className="m-iconbtn" onClick={onClick} aria-label={label} aria-pressed={pressed}>
      {children}
    </button>
  );
}

/** A panel that slides up from the bottom over a dimmed screen. Back or a tap outside closes it. */
export function Sheet({ open, onClose, title, children }: { open: boolean; onClose: () => void; title?: string; children: ReactNode }) {
  useBackHandler(() => {
    onClose();
    return true;
  }, open);
  // Stay mounted for the closing slide.
  const [shown, setShown] = useState(open);
  useEffect(() => {
    if (open) setShown(true);
  }, [open]);
  if (!shown) return null;
  return (
    <div className={`m-sheet ${open ? "is-open" : "is-closing"}`} onAnimationEnd={() => !open && setShown(false)}>
      <button type="button" className="m-sheet__scrim" aria-label="Close" onClick={onClose} />
      <div className="m-sheet__panel" role="dialog" aria-modal="true" aria-label={title}>
        <span className="m-sheet__handle" aria-hidden="true" />
        {title && <h2 className="m-sheet__title">{title}</h2>}
        {children}
      </div>
    </div>
  );
}

export function SwitchRow({ label, hint, checked, onChange }: { label: string; hint?: string; checked: boolean; onChange: (on: boolean) => void }) {
  return (
    <label className="m-row m-row--switch">
      <span className="m-row__text">
        <span className="m-row__label">{label}</span>
        {hint && <span className="m-row__hint">{hint}</span>}
      </span>
      <input type="checkbox" className="m-switch" checked={checked} onChange={(e) => onChange(e.target.checked)} />
    </label>
  );
}

export function Spinner({ size = 22 }: { size?: number }) {
  return <span className="m-spinner" style={{ width: size, height: size }} aria-hidden="true" />;
}
