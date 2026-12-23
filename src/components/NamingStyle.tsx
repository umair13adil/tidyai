import type { NamingStyle as Style } from "../lib/types";

interface Props {
  style: Style;
  disabled: boolean;
  onChange: (style: Style) => void;
}

/** How new document names look. The choice is remembered for next time. */
export function NamingStyle({ style, disabled, onChange }: Props) {
  return (
    <fieldset className="card row naming-style" disabled={disabled}>
      <legend className="sr-only">Name style</legend>
      <label className="row">
        <span className="small">Date</span>
        <select className="select" value={style.date} onChange={(e) => onChange({ ...style, date: e.target.value as Style["date"] })}>
          <option value="first">First</option>
          <option value="last">Last</option>
          <option value="none">Leave out</option>
        </select>
      </label>
      <label className="row">
        <span className="small">Between words</span>
        <select className="select" value={style.separator} onChange={(e) => onChange({ ...style, separator: e.target.value as Style["separator"] })}>
          <option value="space">Space</option>
          <option value="dash">Dash -</option>
          <option value="underscore">Underscore _</option>
        </select>
      </label>
      <label className="choice">
        <input type="checkbox" checked={style.lowercase} onChange={(e) => onChange({ ...style, lowercase: e.target.checked })} />
        All lowercase
      </label>
      <span className="small">TidyAI remembers this style.</span>
    </fieldset>
  );
}
