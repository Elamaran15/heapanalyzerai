import { GLOSSARY } from "./terms";
import "./glossary.css";

// Both wordings on the page, so readers in either mode can learn the other.
export function GlossaryView() {
  const entries = Object.entries(GLOSSARY).sort(([, a], [, b]) => a.term.localeCompare(b.term));
  return (
    // Focusable: the page has no controls, and keyboard users must still be able to scroll it.
    <article className="glossary" tabIndex={0} aria-labelledby="glossary-h">
      <h1 id="glossary-h">Glossary</h1>
      <p className="lede">The words this app uses, in plain words and technically.</p>
      <dl>
        {entries.map(([id, e]) => (
          <div key={id} id={`term-${id}`}>
            <dt>{e.term}</dt>
            <dd>
              <span className="label">In plain words</span> {e.plain}
            </dd>
            <dd>
              <span className="label">Technically</span> {e.expert}
            </dd>
          </div>
        ))}
      </dl>
    </article>
  );
}
