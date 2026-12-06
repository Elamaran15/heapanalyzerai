import { api } from "../../ipc/api";
import type { NavTargetHit } from "../../ipc/types";
import { monaco } from "../../monaco";
import { useSelection } from "../../state/selection";

export type NavOutcome = { jump: NavTargetHit } | { list: NavTargetHit[] } | { none: true };

// Only a single exact hit may jump unannounced; anything weaker is shown with its label.
export function outcome(hits: NavTargetHit[]): NavOutcome {
  if (hits.length === 0) return { none: true };
  return hits.length === 1 && hits[0].confidence === "exact" ? { jump: hits[0] } : { list: hits };
}

export function registerNavigation(
  ed: monaco.editor.IStandaloneCodeEditor,
  path: () => string | null,
  show: (title: string, hits: NavTargetHit[]) => void,
): monaco.IDisposable {
  // Providers are per language, so ignore every model but this editor's.
  const mine = (m: monaco.editor.ITextModel) => m === ed.getModel() && path() != null;
  const lookup = (call: typeof api.definition, pos: monaco.Position) => call(path()!, pos.lineNumber, pos.column).catch(() => []);
  const def = monaco.languages.registerDefinitionProvider("java", {
    async provideDefinition(model, pos) {
      if (!mine(model)) return [];
      const o = outcome(await lookup(api.definition, pos));
      if ("list" in o) show("Definitions", o.list);
      else if ("jump" in o) {
        const h = o.jump;
        if (h.path === path()) return [{ uri: model.uri, range: new monaco.Range(h.line, 1, h.line, 1) }];
        useSelection.getState().select({ file: h.class_name, line: h.line, path: h.path });
      }
      return [];
    },
  });
  const refs = monaco.languages.registerReferenceProvider("java", {
    async provideReferences(model, pos) {
      if (!mine(model)) return [];
      show("References", await lookup(api.references, pos)); // Monaco's peek has no room for labels or other files
      return [];
    },
  });
  return { dispose: () => (def.dispose(), refs.dispose()) };
}
