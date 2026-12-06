// Bundle Monaco locally: @monaco-editor/react would otherwise load it from a CDN,
// which breaks offline use and violates "no runtime CDN" (S10).
import { loader } from "@monaco-editor/react";
import * as monaco from "monaco-editor";
import EditorWorker from "monaco-editor/editor/editor.worker?worker";

self.MonacoEnvironment = { getWorker: () => new EditorWorker() };
loader.config({ monaco });

export { monaco };
