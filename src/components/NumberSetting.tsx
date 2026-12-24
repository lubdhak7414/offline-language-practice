import { useEffect, useState } from "preact/hooks";

/**
 * A whole-number preference saved when the edit is committed (blur, Enter,
 * the spinner), not on every keystroke: typing "25" used to save 2 and then
 * 25, and clearing the field saved 0 because `Number("")` is 0. Anything that
 * is not a whole number goes back to the stored value. Range clamping stays
 * the backend's job; the stored value comes back through `value`.
 */
export function NumberSetting(props: {
  id: string;
  min: number;
  max?: number;
  value: number;
  onCommit: (n: number) => void;
}) {
  const { id, min, max, value, onCommit } = props;
  const [draft, setDraft] = useState(String(value));
  useEffect(() => setDraft(String(value)), [value]);
  return (
    <input
      id={id}
      type="number"
      inputMode="numeric"
      min={min}
      max={max}
      value={draft}
      onInput={(e) => setDraft((e.target as HTMLInputElement).value)}
      onChange={(e) => {
        const el = e.target as HTMLInputElement;
        const raw = el.value.trim();
        if (!/^\d+$/.test(raw)) {
          // Also on the element: if the typing and this revert render
          // together, the draft never visibly changed and Preact leaves
          // the stale text in the box.
          el.value = String(value);
          setDraft(String(value));
          return;
        }
        const n = Number(raw);
        if (n === value) return;
        onCommit(n);
      }}
    />
  );
}
