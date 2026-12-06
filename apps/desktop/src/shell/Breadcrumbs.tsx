export function Breadcrumbs({ segments }: { segments: string[] }) {
  return (
    <nav className="shell-crumbs" aria-label="Breadcrumbs">
      <ol>
        {segments.map((s, i) => (
          <li key={i} aria-current={i === segments.length - 1 ? "location" : undefined}>
            {i > 0 && <span aria-hidden="true"> › </span>}
            {s}
          </li>
        ))}
      </ol>
    </nav>
  );
}
