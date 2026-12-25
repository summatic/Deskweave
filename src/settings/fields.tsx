import { type ReactNode, useEffect, useState } from "react";

interface CheckProps {
  checked: boolean;
  onChange(checked: boolean): void;
  disabled?: boolean;
  /** What the user has to know before switching it. */
  hint?: ReactNode;
  children: ReactNode;
}

export function Check({ checked, onChange, disabled, hint, children }: CheckProps) {
  return (
    <label className="settings-check">
      <input type="checkbox" checked={checked} disabled={disabled} onChange={(event) => onChange(event.target.checked)} />
      <span>
        {children}
        {hint && <small>{hint}</small>}
      </span>
    </label>
  );
}

interface PickProps<Value extends string | number> {
  label: string;
  value: Value;
  options: readonly (readonly [Value, string])[];
  onChange(value: Value): void;
  hint?: ReactNode;
}

export function Pick<Value extends string | number>({ label, value, options, onChange, hint }: PickProps<Value>) {
  return (
    <label className="settings-line">
      <span>
        {label}
        {hint && <small>{hint}</small>}
      </span>
      <select value={value} onChange={(event) => onChange(options[event.target.selectedIndex][0])}>
        {options.map(([value, name]) => (
          <option key={value} value={value}>
            {name}
          </option>
        ))}
      </select>
    </label>
  );
}

/** What the core keeps. `save` gets the whole of it, and a change that could not be saved is taken back. */
export function useSaved<Value extends object>(load: () => Promise<Value>, save: (value: Value) => Promise<void>) {
  const [value, setValue] = useState<Value>();
  const [error, setError] = useState("");
  useEffect(() => {
    load().then(setValue, (reason) => setError(String(reason)));
  }, []);
  const change = async (part: Partial<Value>) => {
    const next = { ...value!, ...part };
    setValue(next);
    setError("");
    try {
      await save(next);
    } catch (reason) {
      setValue(value);
      setError(String(reason));
    }
  };
  return { value, change, error };
}

export function Problem({ children }: { children: string }) {
  if (!children) return null;
  return (
    <p className="account-warning" role="alert">
      {children}
    </p>
  );
}
