# UI polish review

Date: 2026-11-17. Method: Emil Kowalski's design-engineering rules (`emil-design-eng`, `ui-cheatsheet`), applied to the running UI.
- Screens reviewed: Welcome, git form, Incident story, Threads, Memory and Findings, in the dev mock at 1440×900, dark theme.
- Code checked: `theme/tokens.css`, `styles.css`, `ui/ui.css`, `shell/shell.css`, `shell/Sources.tsx`, `shell/Welcome.tsx` and `shell/ActivityBar.tsx`.

This review builds on `UI-REDESIGN-PROPOSAL.md`. Its layout (activity bar, tabs, panels) is sound. What makes the app feel like a prototype is the **component layer**: fields, buttons, icons, cards and the empty screens. That layer was never finished.

## Why it looks like a prototype

1. **Form fields have no styles.** Tailwind's reset removes the browser's borders and backgrounds from `input` and `select`, and nothing adds them back. The git URL, revision and token fields render as plain text floating on the card. The native `<select>` opens a white popup with near-invisible grey options.
2. **Two button systems.**
   - `.btn` (8 px radius, 6/12 padding) and `.shell-btn` (3 px radius, 2/10 padding) sit side by side.
   - Corner radii in use are 3, 6, 8 and 10 px.
   - Buttons have no pressed state, no transitions and no disabled style.
3. **Unicode glyphs instead of icons.** The activity bar uses ▤ ⫴ ‹› ▥ ⚑ ✦. They render differently in every font and look improvised. The proposal (§4.4) already chose `lucide-react` (ISC licence).
4. **Cards without hierarchy.**
   - The Welcome screen is three identical stacked cards in a narrow column.
   - The main action appears twice: in the header and in the drop zone.
   - The capture commands fall below the fold, with no copy button.
5. **Loose layout details.**
   - On the Incident story, the dump-details card floats centred under a two-column layout.
   - The call-stack list cuts package names mid-word (`java.u… ByteArrayOutputStream`) and wraps "2 locals" onto a second line.
6. **Web-page cues in a desktop app.**
   - Finding titles are underlined links.
   - The theme switch is a long text button ("Theme: follow system").
   - The Windows title bar and the app header stack into two bars.

## Before / After

| Before | After | Why |
|---|---|---|
| `input`, `select` unstyled (Tailwind reset) | One `.field` style: `background: var(--raised)`, `1px solid var(--line)`, 6 px radius, 32 px height, 0 10px padding; `:focus-visible` gets `outline: 2px solid var(--you)` and `outline-offset: 1px` | A field must look like a field. Today the form reads as loose text. |
| Native `<select>` opens a white popup with faint text | Style `select` and `option` with `background: var(--raised)` and `color: var(--fg)`, plus a chevron icon. The few-option selects (revision type, finding status) become a segmented control: Branch · Tag · Commit | With three options, all three should be visible at once, and nothing jarring pops up. |
| Labels sit flush on fields ("Revision type Revision") | Label 12 px, `var(--fg-dim)`, 6 px gap to its field, 16 px between rows. URL on its own row; type and revision on one row; token and "Remember" together | Spacing groups related controls; today everything touches. |
| `.btn` and `.shell-btn`: two sizes, radii 3/6/8/10 | One `Button` with `primary`, `secondary` and `ghost` variants and sizes `sm` (28 px) and `md` (32 px). Radius tokens: `--r-sm: 4px`, `--r-md: 6px`, `--r-lg: 10px` | One shape language reads as one product. |
| No `:active` state on buttons | `transform: scale(0.97)` on `:active`, `transition: transform 160ms var(--ease-out)` | The press should feel acknowledged. |
| Hover changes only the border colour, instantly | `transition: background-color 120ms ease, border-color 120ms ease, color 120ms ease`; secondary buttons fill with `var(--raised)` on hover, gated by `@media (hover: hover)` | Instant colour swaps flicker. A short, specific transition (never `all`) feels calm. |
| No disabled style (the ▲/▼ source buttons) | `opacity: .45; cursor: not-allowed`; no hover or press while disabled | A disabled button should look disabled. |
| Activity-bar glyphs ▤ ⫴ ‹› ▥ ⚑ ✦ | `lucide-react` at 18 px, stroke 1.5: `BookOpen`, `GitBranch`/`ListTree`, `Code2`, `MemoryStick`, `Flag`, `Sparkles`. Selected item gets a 2 px teal bar on the left | Real icons at one stroke weight are the clearest sign of a finished app. |
| "Theme: follow system" text button | Icon button (`SunMoon`) with a tooltip and a three-option menu | The header is for working actions, not settings. |
| Welcome: three identical cards | One large drop zone with an icon, title, primary button and "or drop a .hprof / .hprof.gz". The zone highlights with a teal dashed border on drag-over. Below it, two quieter rows: "Source code (optional)" and "No dump yet?" with copy-to-clipboard commands | The first screen should have one obvious thing to do. |
| Primary action shown twice on Welcome | Hide the header's "Open heap dump" until a dump is open | Two identical buttons compete. |
| Header shows a raw path `C:\dumps\shop-api-….hprof` | File name in medium weight; the folder dimmed and cut from the start with `direction: rtl` ellipsis; full path in a tooltip | The name is what you scan for. |
| Dump-details card floats centred under the story | Move it into the right column as a compact "Dump" card under "Threads when the dump was written", in the same card style | Every block should sit on the layout grid. |
| Call stack cuts `java.u… ByteArrayOutputStream` and wraps "2 locals" | Two columns: short `Class.method` on the left (full name in a tooltip), `File.java:88` on the right in `var(--fg-dim)`; locals as a small badge; `white-space: nowrap; text-overflow: ellipsis` | Cutting the useful part and wrapping metadata makes the list ragged. |
| Numbers in tables shift width (Objects, Shallow size, Retained) | `font-variant-numeric: tabular-nums` on numeric columns, right-aligned | Digits line up and don't jitter when sorting. |
| Finding titles as underlined links | Whole row clickable; title in `var(--fg)` with weight 500; hover fill `var(--raised)`; selected row `var(--select)` | A desktop table selects rows; it doesn't link. |
| Severity filter chips styled ad hoc | Toggle chips in the shared style: 24 px, 4 px radius, outline when off, tinted fill when on, with the count in tabular numbers | Same component everywhere. |
| Cards: `1px solid var(--line)`, flat | Keep the hairline but make it semi-transparent (`color-mix(in srgb, var(--fg) 8%, transparent)`). Add a soft shadow on raised layers only (popovers, palette, dialogs): `0 8px 24px rgb(0 0 0 / .28)` | Semi-transparent edges look finer on both themes. Shadows mark what floats. |
| Large headings at default tracking | `letter-spacing: -0.02em` on the 24 px and larger titles; body text capped at `max-width: 65ch` | Big type looks loose without tighter tracking. |
| Popovers (term definitions) appear with no origin | 150 ms `opacity` + `scale(.97 → 1)`, `transform-origin` at the trigger, `ease-out` | A small popover should grow from what you clicked. |
| Command palette | Keep it **without** animation | It's opened by keyboard many times a day; animation would make it feel slow. |
| Easing tokens: none | `--ease-out: cubic-bezier(.23,1,.32,1)`, `--ease-in-out: cubic-bezier(.77,0,.175,1)`; durations 120–200 ms; reduced motion keeps only opacity | Strong custom curves feel deliberate; the built-in ones feel soft. |
| Native title bar + app header = two bars | Optional later step: `decorations: false` with a custom 36 px title bar (drag region, logo, file name, window buttons), like VS Code | Saves a row and looks like one product, but it's a bigger change with Windows edge cases (snap, double-click maximise). |

## Suggested order

1. **Foundation**
   - Tokens: radii, easings, hairline colour.
   - One `Button`, `Field`, `Select`/`Segmented` and `Chip` component.
   - Replace `.btn`/`.shell-btn` everywhere and delete the legacy aliases in `styles.css`.
   - Install `lucide-react` and swap the activity-bar glyphs.
   - This alone fixes the screenshots that look unfinished.
2. **Screens**
   - Welcome and git form redesign.
   - Header file name and theme icon.
   - Dump card into the story grid.
   - Call-stack rows, tabular numbers, findings rows and chips.
3. **Polish (optional)**
   - Popover motion, drag-over state.
   - Custom title bar.
   - Light-theme pass.
   - `break-ui` pass with long class names, huge counts and empty lists.

Checks for each step:
- `pnpm build` and vitest.
- The axe check in the Playwright e2e (WCAG AA contrast; the tokens already pass 4.5:1).
- Screenshots of the same screens before and after, both themes.
