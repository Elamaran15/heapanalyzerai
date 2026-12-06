import { useQuery } from "@tanstack/react-query";
import { api } from "../../ipc/api";
import { isUnavailable } from "../../ipc/queries";
import type { AiConfig } from "../../ipc/types";
import { isLocalConn } from "./aiStatus";

export { isLocalConn };

const optional = <T,>(p: Promise<T>, none: T) => p.catch((e) => (isUnavailable(e) ? none : Promise.reject(e)));
export const useAiConfig = () => useQuery({ queryKey: ["ai-connections"], queryFn: () => optional<AiConfig>(api.aiConnections(), { active: null, connections: [] }), retry: false });
export const useAiDetect = () => useQuery({ queryKey: ["ai-detect"], queryFn: () => optional(api.aiDetect(), []), retry: false, staleTime: Infinity });
