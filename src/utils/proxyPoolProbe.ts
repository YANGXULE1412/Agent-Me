import { Channel, invoke } from "@tauri-apps/api/core";
import type { ProxyPoolNodeTestResult, ProxyPoolSubLatency } from "../state/uiTypes";
import type { ProviderId, SubscriptionNode } from "../types";

type ProbeRequest = {
  providerId: ProviderId;
  rawProxies: string[];
  subscriptionNodes: SubscriptionNode[] | null;
  bypassTun?: boolean;
};

type Progress = {
  nodeId: string | null;
  manualIndex: number | null;
  latencyMs: number;
  targetBlocked: boolean;
  timedOut: boolean;
};

// The command still returns the complete results, including diagnostics. Only
// normalized, saved pools may associate a manual index with a row during a run.
export async function probePoolNodes(
  request: ProbeRequest,
  onRow?: (key: string, entry: ProxyPoolSubLatency) => void,
) {
  const times = new Map<string, number>();
  const allowed = new Set(request.subscriptionNodes?.filter(n => n.enabled).map(n => n.id));
  const onProgress = new Channel<Progress>();
  let timer: ReturnType<typeof setTimeout> | undefined;
  const stalled = new Promise<never>((_, reject) => {
    // Time since the last reply, not a deadline for an entire large subscription.
    const arm = () => {
      clearTimeout(timer);
      timer = setTimeout(() => reject(new Error("代理池测速长时间无响应，请重试")), 60_000);
    };
    arm();
    onProgress.onmessage = ({ nodeId, manualIndex, latencyMs, targetBlocked, timedOut }) => {
      arm();
      if (!onRow) return;
      const key = nodeId ? (allowed.has(nodeId) ? nodeId : undefined)
        : manualIndex != null ? request.rawProxies[manualIndex] : undefined;
      if (!key || times.has(key)) return;
      const measuredAt = Date.now();
      times.set(key, measuredAt);
      onRow(key, { latencyMs, targetBlocked, measuredAt, ok: latencyMs > 0 && !targetBlocked,
        message: timedOut ? "超时" : "" });
    };
  });
  try {
    const rows = await Promise.race([
      invoke<ProxyPoolNodeTestResult[]>("test_proxy_pool", { ...request, onProgress }), stalled,
    ]);
    return rows.map(row => ({ ...row, measuredAt: times.get(row.nodeId || row.proxy) ?? Date.now() }));
  } finally {
    clearTimeout(timer);
    onProgress.onmessage = () => {};
  }
}
