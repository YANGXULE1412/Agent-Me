import type { AccountActiveRoute, AccountRecord, ManagerSnapshot, ProxyPool, RelayProxyConfig } from "../types";
import { isMobilePlatform } from "./accountHelpers";

export function isDesktopOnlyRoute(
  pool: ProxyPool | null | undefined,
  nodeId?: string | null,
  viaRelay = false
): boolean {
  if (!pool) return viaRelay;
  if (nodeId?.trim()) return !nodeId.startsWith("manual:");
  return !pool.proxies.length && Boolean(pool.subscriptionNodes?.some((node) => node.enabled));
}

export type RouteChoice = Pick<AccountRecord, "proxyPoolId" | "proxyPoolNodeId" | "proxyUrl" | "proxyViaRelay">;

export function routeChoice(a: RouteChoice): RouteChoice {
  return { proxyPoolId: a.proxyPoolId, proxyPoolNodeId: a.proxyPoolNodeId,
    proxyUrl: a.proxyUrl, proxyViaRelay: a.proxyViaRelay };
}

export function canRestoreRoute(state: ManagerSnapshot, previous: RouteChoice): boolean {
  const pool = state.proxyPools?.find((p) => p.id === previous.proxyPoolId);
  const node = previous.proxyPoolNodeId;
  if (isMobilePlatform(state.platform) && isDesktopOnlyRoute(pool, node, previous.proxyViaRelay)) return false;
  if (previous.proxyViaRelay && !state.settings?.relayProxy?.enabled) return false;
  if (!previous.proxyPoolId) return !node;
  if (!pool) return false;
  if (node?.startsWith("manual:")) return pool.proxies.includes(node.slice(7));
  return (!node && pool.proxies.length > 0) ||
    Boolean(pool.subscriptionNodes?.some((n) => (!node || n.id === node) && n.enabled && !n.unsupported));
}

export function sameAccountRoute(a: AccountRecord, b: AccountRecord): boolean {
  return a.uuid === b.uuid && a.providerId === b.providerId && a.createdAtMs === b.createdAtMs &&
    a.proxyPoolId === b.proxyPoolId && a.proxyPoolNodeId === b.proxyPoolNodeId &&
    a.proxyUrl === b.proxyUrl && a.proxyViaRelay === b.proxyViaRelay &&
    a.proxySessionNonce === b.proxySessionNonce;
}

export function proxyHealthKey(providerId: string, uuid: string): string {
  return `${providerId}:${uuid}`;
}

export function poolRevision(pool: ProxyPool): string {
  return [pool.updatedAtMs ?? 0, pool.subscriptionUpdatedAtMs ?? 0,
    pool.bypassTun ?? true, Boolean(pool.dynamicRotating)].join("/");
}

function sameRelay(a?: RelayProxyConfig, b?: RelayProxyConfig): boolean {
  return a?.enabled === b?.enabled && a?.poolId === b?.poolId && a?.nodeId === b?.nodeId &&
    a?.manualUrl === b?.manualUrl && a?.bypassTun === b?.bypassTun;
}

// A result belongs to a particular choice of route. Switching A → B → A must
// also invalidate an unfinished test from the first visit to A.
export class AccountRouteChecks {
  private readonly checks = new Map<string, {
    account: AccountRecord;
    poolUpdated?: string;
    route?: AccountActiveRoute;
    manual: boolean;
  }>();
  private accounts?: ManagerSnapshot["accounts"];
  private pools?: ManagerSnapshot["proxyPools"];
  private routes?: ManagerSnapshot["activeRoutes"];
  private relay?: RelayProxyConfig;
  private updates = new Map<string, string>();
  private nodes = new Map<string, AccountActiveRoute>();

  private poolUpdate(account: AccountRecord) {
    return this.updates.get((account.proxyViaRelay ? this.relay?.poolId : account.proxyPoolId) ?? "");
  }

  sync(state: ManagerSnapshot, invalidate: (key: string, resolved?: AccountRecord) => void): void {
    const relayChanged = !sameRelay(this.relay, state.settings?.relayProxy);
    if (!relayChanged && this.accounts === state.accounts && this.pools === state.proxyPools && this.routes === state.activeRoutes) return;
    this.relay = state.settings?.relayProxy;
    if (this.pools !== state.proxyPools) {
      this.pools = state.proxyPools;
      this.updates = new Map(state.proxyPools?.map((pool) => [pool.id, poolRevision(pool)]));
    }
    if (this.routes !== state.activeRoutes) {
      this.routes = state.activeRoutes;
      this.nodes = new Map(state.activeRoutes?.map((r) => [proxyHealthKey(r.providerId, r.uuid), r]));
    }
    this.accounts = state.accounts;
    if (!this.checks.size) return;
    const byKey = new Map(state.accounts.map((a) => [proxyHealthKey(a.providerId, a.uuid), a]));
    for (const [key, check] of this.checks) {
      const account = byKey.get(key);
      const route = this.nodes.get(key);
      const sameChoice = account && sameAccountRoute(account, check.account) &&
        !(account.proxyViaRelay && relayChanged) && check.poolUpdated === this.poolUpdate(account);
      if (!sameChoice ||
          check.route?.nodeId !== route?.nodeId || check.route?.displayLabel !== route?.displayLabel ||
          check.route?.actualProxy !== route?.actualProxy) {
        this.checks.delete(key);
        // A newly resolved pool selection can arrive after the save snapshot.
        invalidate(key, sameChoice && route ? account : undefined);
      } else {
        check.account = account;
      }
    }
  }

  canRefresh(account: AccountRecord): boolean {
    return !this.checks.get(proxyHealthKey(account.providerId, account.uuid))?.manual;
  }

  private track(account: AccountRecord, manual: boolean) {
    const key = proxyHealthKey(account.providerId, account.uuid);
    const check = { account, manual, poolUpdated: this.poolUpdate(account), route: this.nodes.get(key) };
    this.checks.set(key, check);
    return {
      isCurrent: () => this.checks.get(key) === check,
      finish: () => { check.manual = false; },
    };
  }

  begin(account: AccountRecord): () => boolean {
    return this.track(account, false).isCurrent;
  }

  beginManual(account: AccountRecord) {
    return this.track(account, true);
  }
}
