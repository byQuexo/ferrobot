import type { JSX } from "preact";
import { AlertTriangle } from "lucide-preact";

import { useApp } from "../context.ts";

/** A banner while the daemon is another version than the app: one the app did not start itself,
 * so it leaves it running. */
export function DaemonVersion(): JSX.Element | null {
  const { health } = useApp();
  const app = window.__FERROBOT_SHELL__?.version;
  if (!app || !health?.version || health.version === app) return null;
  const monitor = navigator.userAgent.includes("Windows") ? "Task Manager" : "Activity Monitor";
  return (
    <div class="version-banner" role="alert">
      <AlertTriangle size={16} />
      <span>
        The running ferrobotd is {health.version}, this app is {app}, so some things may fail. Quit
        ferrobot, end ferrobotd in {monitor}, then open ferrobot again.
      </span>
    </div>
  );
}
