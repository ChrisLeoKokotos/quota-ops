"use client";

import { WORKSPACE_GROUPS, type WorkspaceView } from "@/lib/workspace-navigation";
import { useLocale } from "./locale-provider";

const ICONS: Record<WorkspaceView, string> = {
  overview: "M3 11 12 4l9 7M5 10v10h14V10",
  accounts: "M4 5h16v14H4zM8 9h8M8 13h8",
  usage: "M3 12h4l3-7 4 14 3-7h4",
  analytics: "M4 19V5M4 19h16M8 15v-3m4 3V8m4 7v-5m4 5V6",
  advisor: "M12 3l2.5 6.5L21 12l-6.5 2.5L12 21l-2.5-6.5L3 12l6.5-2.5L12 3Z",
  forecasts: "M12 22a10 10 0 1 0 0-20 10 10 0 0 0 0 20ZM12 6v6l4 2",
  settings: "M4 6h16M4 12h16M4 18h16M8 3v6m8 0v6m-5 0v6",
  help: "M12 22a10 10 0 1 0 0-20 10 10 0 0 0 0 20ZM9 9a3 3 0 1 1 4 3v2m-1 3h.01",
};

export function WorkspaceNavigation({ view }: { view: WorkspaceView }) {
  const { t } = useLocale();
  return (
    <nav className="sidebar-nav" aria-label={t("Primary navigation")}>
      <div className="workspace-nav-groups">
        {WORKSPACE_GROUPS.map(group => (
          <div className="workspace-nav-group" key={group.label} role="group" aria-label={t(group.label)}>
            <span className="workspace-nav-label" aria-hidden="true">{t(group.label)}</span>
            {group.items.map(item => (
              <a key={item.id} className={"nav-item" + (item.id === view ? " active" : "")}
                href={"#" + item.id} title={t(item.label)} aria-label={t(item.label)}
                aria-current={item.id === view ? "page" : undefined}>
                <svg aria-hidden="true" width="18" height="18" viewBox="0 0 24 24" fill="none"
                  stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round">
                  <path d={ICONS[item.id]} />
                </svg>
                <span>{t(item.label)}</span>
              </a>
            ))}
          </div>
        ))}
      </div>
      <label className="workspace-mobile-nav">
        <span className="workspace-mobile-label">{t("Workspace section")}</span>
        <select aria-label={t("Workspace section")} value={view}
          onChange={event => { window.location.hash = event.target.value; }}>
          {WORKSPACE_GROUPS.map(group => <optgroup key={group.label} label={t(group.label)}>
            {group.items.map(item => <option key={item.id} value={item.id}>{t(item.label)}</option>)}
          </optgroup>)}
        </select>
      </label>
    </nav>
  );
}
