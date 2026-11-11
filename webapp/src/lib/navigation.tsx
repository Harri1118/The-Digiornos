import { useSyncExternalStore, type MouseEvent, type ReactNode } from "react";

// Two screens, no router library: the path is read from the address bar, in-app links push a new
// history entry, and back/forward (popstate) re-render. The server serves index.html for every path
// (src/index.ts), so a reload or a direct visit to /game works too.

const subscribe = (onChange: () => void) => {
  window.addEventListener("popstate", onChange);
  return () => window.removeEventListener("popstate", onChange);
};

export const usePathname = () => useSyncExternalStore(subscribe, () => window.location.pathname);

// The game id in "/<prefix>/<uuid>" (e.g. gameIdIn("/game/1b9…", "game")), or null.
export function gameIdIn(path: string, prefix: "game" | "lobby"): string | null {
  const m = new RegExp(`^/${prefix}/([0-9a-f-]{36})/?$`, "i").exec(path);
  return m ? m[1]!.toLowerCase() : null;
}

export function navigate(path: string) {
  if (path === window.location.pathname) return;
  window.history.pushState(null, "", path);
  // pushState doesn't fire popstate itself: tell usePathname.
  window.dispatchEvent(new PopStateEvent("popstate"));
}

// A real link (so it can be opened in a new tab), navigating in-app on a plain click.
export function Link({ to, className, children, ...rest }: { to: string; className?: string; children: ReactNode; title?: string; "aria-label"?: string }) {
  const onClick = (e: MouseEvent<HTMLAnchorElement>) => {
    if (e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
    e.preventDefault();
    navigate(to);
  };
  return (
    <a href={to} className={className} onClick={onClick} {...rest}>
      {children}
    </a>
  );
}
