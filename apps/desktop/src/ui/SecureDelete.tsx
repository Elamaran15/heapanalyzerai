import { useState } from "react";
import { create } from "zustand";
import { api } from "../ipc/api";
import { visibleText } from "../ipc/escape";
import { ConfirmDialog } from "./ConfirmDialog";

const useFlag = create<{ open: boolean }>(() => ({ open: false }));
export const openSecureDelete = () => useFlag.setState({ open: true });

export function SecureDeleteDialog({ onDeleted }: { onDeleted: () => void }) {
  const open = useFlag((s) => s.open);
  const [error, setError] = useState<string | null>(null);
  const close = () => {
    setError(null);
    useFlag.setState({ open: false });
  };
  return (
    <ConfirmDialog
      open={open}
      title="Delete this analysis?"
      body="This removes everything Heap-Analyzer AI stored for this dump from this computer, including its audit log. The dump file itself is not touched. On SSDs, deleted data may survive in the drive's spare blocks."
      confirm="Delete securely"
      cancel="Cancel"
      error={error}
      onCancel={close}
      onConfirm={() =>
        api.deleteAnalysis().then(
          () => {
            close();
            onDeleted();
          },
          (e) => setError(visibleText(String(e)).text),
        )
      }
    />
  );
}
