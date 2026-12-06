import { useEffect, useId, useRef, useState } from "react";
import { api, type McpApprovalRequest, type McpScope } from "../ipc/api";
import { visibleText } from "../ipc/escape";

/** FR-MCP-02: an agent's MCP session asks to read analyses. Deny has focus; one prompt at a time, oldest first. */
export function McpApproval() {
  const [queue, setQueue] = useState<McpApprovalRequest[]>([]);
  const [error, setError] = useState<string | null>(null);
  const id = useId();
  const ref = useRef<HTMLDialogElement>(null);
  const deny = useRef<HTMLButtonElement>(null);
  const req = queue[0];

  useEffect(() => {
    const offs = [
      api.onMcpApproval((r) => setQueue((q) => [...q, r])),
      // The engine gave up waiting (timeout): drop the stale prompt.
      api.onMcpApprovalClosed((gone) => setQueue((q) => q.filter((r) => r.id !== gone))),
    ];
    return () => offs.forEach((p) => p.then((off) => off()).catch(() => {}));
  }, []);

  useEffect(() => {
    const d = ref.current;
    if (!d) return;
    if (req && !d.open) {
      d.showModal();
      deny.current?.focus();
    } else if (!req && d.open) d.close();
  }, [req]);

  const answer = (scope: McpScope | null) => {
    if (!req) return;
    api
      .mcpDecide(req.id, scope)
      .then(() => {
        setError(null);
        setQueue((q) => q.slice(1));
      })
      .catch((e) => setError(String(e)));
  };

  const client = req ? visibleText(req.client, 100).text || "An unnamed agent" : "";
  return (
    <dialog ref={ref} className="confirm" aria-labelledby={`${id}t`} aria-describedby={`${id}b`} onCancel={(e) => { e.preventDefault(); answer(null); }}>
      <h2 id={`${id}t`}>Allow an AI agent to read this machine's heap analyses?</h2>
      <div id={`${id}b`}>
        <p>
          <strong>{client}</strong> {req?.client_version && `${visibleText(req.client_version, 40).text} `}(process {req?.pid}) started an MCP session. The name is what the agent says about itself and can be faked.
        </p>
        <p>The agent may have shell or file access, so anything it reads can leave this app. The approval lasts until that agent session ends.</p>
        <ul>
          <li><strong>Summaries</strong>: sizes, classes, threads, findings. Thread names and other text from the dump are sent only as hashes.</li>
          <li><strong>Redacted values</strong>: also text from the dump, with secrets masked and length capped.</li>
        </ul>
      </div>
      {error && <p role="alert">{error}</p>}
      <div className="flex gap-2">
        <button ref={deny} className="btn" onClick={() => answer(null)}>Deny</button>
        <button className="btn btn-primary" onClick={() => answer("summaries")}>Allow summaries</button>
        <button className="btn" onClick={() => answer("redacted")}>Allow redacted values</button>
      </div>
    </dialog>
  );
}
