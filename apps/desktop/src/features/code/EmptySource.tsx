import { isJdk } from "../../ipc/api";
import { visibleText } from "../../ipc/escape";

/** Why a class has no source, by where it comes from; the backend's "No source for X" would only repeat the name. */
export const notInFolder = (className: string | null) =>
  className && isJdk(className) ? "Part of the Java runtime, so it is not in your source folder." : "Not in your source folder: a library, or code generated at build time.";

// The header above the editor names the class, so this says only why there is no code.
export function EmptySource({ className, onConnect, reason }: { className: string | null; onConnect?: () => void; reason?: string }) {
  if (onConnect)
    return (
      <div className="p-6 text-sm [overflow-wrap:anywhere]">
        <p className="mb-3">Without the source code, only the call stack is available.</p>
        <button className="btn btn-primary h-auto py-2 whitespace-normal text-left" onClick={onConnect}>
          Connect the folder that holds this application's source code
        </button>
      </div>
    );
  const own = reason && !/^(no source|not in your source folder)/i.test(reason.trim()) ? visibleText(reason).text : null;
  return (
    <div className="p-6 text-sm muted [overflow-wrap:anywhere]">
      <p>{own ?? notInFolder(className)}</p>
    </div>
  );
}
