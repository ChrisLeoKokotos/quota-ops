export const WORKSPACE_GROUPS = [
  { label: "Workspace", items: [
    { id: "overview", label: "Overview", description: "Your local AI workspace at a glance." },
    { id: "accounts", label: "Accounts", description: "Manage account details and manual readings." },
    { id: "usage", label: "Usage & Quotas", description: "Inspect quota windows, reset times and collection status." },
  ] },
  { label: "Intelligence", items: [
    { id: "analytics", label: "Token Analytics", description: "Explore locally observed token usage and coverage." },
    { id: "advisor", label: "Smart Advisor", description: "Compare accounts for the task you want to run." },
    { id: "forecasts", label: "Forecasts", description: "Inspect existing trend-adjusted headroom estimates." },
  ] },
  { label: "System", items: [
    { id: "settings", label: "Settings", description: "Manage appearance, notifications and privacy preferences." },
    { id: "help", label: "Help & shortcuts", description: "Find keyboard shortcuts and local collection guidance." },
  ] },
] as const;

export const WORKSPACE_VIEWS = WORKSPACE_GROUPS.flatMap(group => [...group.items]);
export type WorkspaceView = (typeof WORKSPACE_VIEWS)[number]["id"];

/** Hash-only navigation works in the static export and the packaged protocol.
 * No arbitrary paths, network navigation or new storage permission is needed. */
export function workspaceViewFromHash(hash: string): WorkspaceView {
  return WORKSPACE_VIEWS.find(item => "#" + item.id === hash)?.id ?? "overview";
}

export function workspaceViewInfo(view: WorkspaceView) {
  return WORKSPACE_VIEWS.find(item => item.id === view)!;
}
