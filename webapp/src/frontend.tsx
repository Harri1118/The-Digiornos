/**
 * This file is the entry point for the React app, it sets up the root
 * element and renders the current screen to the DOM.
 *
 * It is included in `src/index.html`.
 */

import { lazy, StrictMode, Suspense } from "react";
import { createRoot } from "react-dom/client";
import "./index.css";
import Menu from "./components/menu/menu";
import AdminPage from "./admin/adminPage";
import AgentsPage from "./agents/agentsPage";
import { GameProvider } from "./context/gameContext";
import { gameIdIn, usePathname } from "./lib/navigation";
import { OnlineGameProvider } from "./online/onlineGameContext";

// The game (map, panels, ArcGIS) loads only when /game is opened, not on the menu.
const App = lazy(() => import("./App"));

const loading = <div className="screen-loading">Loading the game…</div>;

// "/" is the menu (also "/lobby/<id>", an online game's lobby); "/game" is a dev game on this screen;
// "/game/<id>" is an online game on the server; "/admin" is the admin page; "/agents" is how to connect your own AI agent. Any other path shows the menu.
function Screen() {
  const path = usePathname();
  if (path === "/admin" || path === "/admin/") return <AdminPage />;
  if (path === "/agents" || path === "/agents/") return <AgentsPage />;
  if (path === "/game" || path === "/game/") {
    return (
      // Mounted fresh each time /game opens: a new local game from the menu's setup.
      <GameProvider>
        <Suspense fallback={loading}>
          <App />
        </Suspense>
      </GameProvider>
    );
  }
  const onlineId = gameIdIn(path, "game");
  if (onlineId) {
    return (
      // key: switching games starts from a fresh snapshot.
      <OnlineGameProvider key={onlineId} gameId={onlineId}>
        <Suspense fallback={loading}>
          <App />
        </Suspense>
      </OnlineGameProvider>
    );
  }
  return <Menu />;
}

const elem = document.getElementById("root")!;
const app = (
  <StrictMode>
    <Screen />
  </StrictMode>
);

// https://bun.com/docs/bundler/hot-reloading#import-meta-hot-data
(import.meta.hot.data.root ??= createRoot(elem)).render(app);
