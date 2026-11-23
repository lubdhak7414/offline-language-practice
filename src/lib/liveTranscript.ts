/**
 * The live transcript as a pure reducer.
 *
 * The provider sends text in fragments. `done: false` adds to the turn that
 * is open for that speaker; `done: true` closes it. A closing event may carry
 * only the last fragment (usually empty) or the whole turn again, because the
 * two providers differ and the wire format is not confirmed yet (guide
 * section 5, items 3 and 4); a final text that starts with what is already
 * there replaces it, anything else is appended. Turns of the two speakers
 * never interleave: a new speaker closes the other's open turn.
 */
export type LiveRole = "user" | "model";

export type LiveTurn = {
  id: number;
  role: LiveRole;
  text: string;
  /** Still receiving fragments. */
  open: boolean;
};

function nextId(turns: readonly LiveTurn[]): number {
  return turns.reduce((max, t) => Math.max(max, t.id), 0) + 1;
}

export function applyLiveText(
  turns: readonly LiveTurn[],
  role: LiveRole,
  text: string,
  done: boolean,
): LiveTurn[] {
  const next = turns.map((t) => (t.open && t.role !== role ? { ...t, open: false } : t));
  const last = next[next.length - 1];
  if (last && last.open && last.role === role) {
    const whole = done && text !== "" && last.text !== "" && text.startsWith(last.text);
    next[next.length - 1] = { ...last, text: whole ? text : last.text + text, open: !done };
    return next;
  }
  // Nothing open: an empty fragment has nothing to show.
  if (text === "") return next;
  next.push({ id: nextId(next), role, text, open: !done });
  return next;
}

/** A turn boundary or an interruption: nothing stays open. */
export function closeLiveTurns(turns: readonly LiveTurn[]): LiveTurn[] {
  return turns.some((t) => t.open) ? turns.map((t) => (t.open ? { ...t, open: false } : t)) : [...turns];
}
