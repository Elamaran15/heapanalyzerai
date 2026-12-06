import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "../ipc/api";
import { visibleText } from "../ipc/escape";
import { ConfirmDialog } from "./ConfirmDialog";

export function OfflineBadge() {
  const qc = useQueryClient();
  const [ask, setAsk] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const { data } = useQuery({ queryKey: ["privacy"], queryFn: api.privacyStatus, staleTime: Infinity });
  const set = (offline: boolean) => {
    setError(null);
    api.setOffline(offline).then(
      (s) => {
        qc.setQueryData(["privacy"], s);
        setAsk(false);
      },
      (e) => {
        setError(visibleText(String(e)).text);
        // turning offline on has no dialog to show the error in
        if (offline) setAsk(true);
      },
    );
  };
  if (!data) return <span />;
  return (
    <>
      <button className="btn" aria-label={`${data.offline ? "Offline" : "Online"}: offline mode is ${data.offline ? "on" : "off"}. Change`} onClick={() => (data.offline ? setAsk(true) : set(true))}>
        {data.offline ? "Offline" : "Online"}
      </button>
      <ConfirmDialog
        open={ask}
        title="Allow network use?"
        body="Git sources and AI connections you set up may then use the network. Your dump is never uploaded by this switch alone. The change is logged."
        confirm="Allow network"
        cancel="Stay offline"
        error={error}
        onConfirm={() => set(false)}
        onCancel={() => {
          setAsk(false);
          setError(null);
        }}
      />
    </>
  );
}
