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
import { GameProvider } from "./context/gameContext";
import { usePathname } from "./lib/navigation";

// The game (map, panels, ArcGIS) loads only when /game is opened, not on the menu.
const App = lazy(() => import("./App"));

// "/" is the menu; "/game" is the game. Any other path shows the menu.
function Screen() {
  const path = usePathname();
  if (path === "/game" || path === "/game/") {
    return (
      // Mounted fresh each time /game opens: a new local game from the menu's setup.
      <GameProvider>
        <Suspense fallback={<div className="screen-loading">Loading the game…</div>}>
          <App />
        </Suspense>
      </GameProvider>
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
