import { LIVE_CONSENT_PARAGRAPHS } from "../lib/live";

/**
 * The notice a learner accepts before live conversation can start.
 *
 * An inline region, not a modal: it sits where the choice is made (Settings,
 * and the Live screen when consent is missing), so nothing traps focus and
 * the text can be read at leisure. Accepting is an explicit button press, and
 * the version it records is the one the backend checks in `live_start`.
 */
export function LiveConsent(props: {
  /** True when the saved consent version is current. */
  accepted: boolean;
  /** `h2` on the Live screen (under its h1), `h3` inside a Settings section. */
  level: 2 | 3;
  disabled?: boolean;
  onAccept: () => void;
  onWithdraw?: () => void;
}) {
  const { accepted, level, disabled, onAccept, onWithdraw } = props;
  const Heading = level === 2 ? "h2" : "h3";
  return (
    <div class="live-consent">
      <Heading>What live conversation shares</Heading>
      {LIVE_CONSENT_PARAGRAPHS.map((text) => (
        <p key={text}>{text}</p>
      ))}
      {accepted ? (
        <div class="row">
          <span>You accepted this notice.</span>
          {onWithdraw && (
            <button type="button" disabled={disabled} onClick={onWithdraw}>
              Withdraw
            </button>
          )}
        </div>
      ) : (
        <div class="row">
          <button type="button" class="primary" disabled={disabled} onClick={onAccept}>
            I understand and accept
          </button>
        </div>
      )}
    </div>
  );
}
