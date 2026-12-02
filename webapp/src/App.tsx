import "@arcgis/core/assets/esri/themes/dark/main.css";
import "./index.css";
import MapView from "@arcgis/core/views/MapView";
import { useEffect, useRef, useState, type CSSProperties } from "react";
import ArcGISMap from "@arcgis/core/Map";
import { Braces, ChevronLeft, ChevronRight, CircleHelp, FlaskConical, LocateFixed, LogOut, Play, Trophy } from "lucide-react";
import ElapsedTime, { TimeLeft } from "./components/elapsedTime";
import DevMenu from "./components/devMenu";
import LeftSidePanel from "./components/leftSidePanel";
import PlayerStats from "./components/playerStats";
import RightSidePanel from "./components/rightSidePanel";
import ChatBox from "./components/ui/chatbox";
import Invite, { type SitdownRequest } from "./components/ui/invite";
import GroupChatBox from "./components/ui/groupchatbox";
import AuctionBox from "./components/ui/auctionbox";
import OnlineDmWindow from "./components/online/dmWindow";
import OnlineSitdownWindow from "./components/online/sitdownWindow";
import OnlineAuctionWindow from "./components/online/auctionWindow";
import { useOnline } from "./online/onlineContext";
import type { Sitdown } from "./online/api";
import Transfer from "./components/ui/transfer";
import Scoreboard from "./components/ui/scoreboard";
import PropertiesJson from "./components/ui/propertiesJson";
import Modal from "./components/ui/modal";
import Walkthrough, { guideSteps } from "./components/walkthrough";
import { closeGuide, initialGuide, reopenGuide } from "./game/guide";
import Extent from "@arcgis/core/geometry/Extent";
import * as webMercatorUtils from "@arcgis/core/geometry/support/webMercatorUtils";
import * as reactiveUtils from "@arcgis/core/core/reactiveUtils";
import { PropertyLayer } from "./map/propertyLayer";
import type { Property } from "./entities/property/property";
import { useGame, type ActionResult } from "./context/gameContext";
import { UiActionsContext, type UiActions } from "./context/uiActions";
import type { Player } from "./entities/player/player";

const NO_SITDOWNS: Sitdown[] = [];
// The map stays on the NY–NJ–CT tri-state area (in Web Mercator, the basemap's projection).
const TRI_STATE = webMercatorUtils.geographicToWebMercator(
  new Extent({ xmin: -75.4, ymin: 39.9, xmax: -71.8, ymax: 41.7, spatialReference: { wkid: 4326 } }),
) as Extent;
// NYC: the view with no properties, and the start before fitting to them.
const NYC_CENTER: [number, number] = [-73.94, 40.7];
const NYC_ZOOM = 11;
// The home view leaves at least this much room (px) between the properties it fits and the view's edges.
const HOME_MARGIN_PX = 40;
// Metres per pixel at zoom level z, from the view's own zoom and resolution (each level halves it; the
// vector basemap numbers its levels one off the 256-px tiling scheme, so don't hard-code that).
const zoomResolution = (view: MapView, z: number) => view.resolution * 2 ** (view.zoom - z);
// A property picked in the sidebar: the view centres on it, its outline expanded by this much, and at
// least at street zoom (scale 1:4,514, ~1.2 m/px: a few blocks; a scale, since this basemap's zoom
// numbers are one off the 256-px scheme): a house shows with its street, a big lot whole.
const PROPERTY_PADDING = 1.5;
const STREET_SCALE = 4514;

// ArcGIS only keeps the view's centre inside `constraints.geometry`, and a fixed min zoom shows more
// of the world on a bigger window. So, from the view's size and rotation: minScale stops zooming out
// once the view (its bounding box, if rotated) would outgrow the tri-state, and the centre may only go
// where the whole view stays inside it.
// Never update these constraints during an animation (zoom or rotation): the centre box depends on the
// zoom, and handing ArcGIS a new box (or minScale) on every frame made it re-clamp the centre each frame,
// which jittered. Both are set when the size changes and when the view settles (see the watches), and
// only assigned when they changed: assigning even an equal box makes ArcGIS re-apply it, which ends
// stationary, which re-ran this, forever (a loop while idle).
function viewBox(view: MapView, rotation = view.rotation) {
  const angle = (rotation * Math.PI) / 180;
  const cos = Math.abs(Math.cos(angle));
  const sin = Math.abs(Math.sin(angle));
  return { boxWidth: view.width * cos + view.height * sin, boxHeight: view.width * sin + view.height * cos };
}

// `rotation`: the view's, or the one a goTo is about to reach (the home view's 0).
function limitZoomOut(view: MapView, rotation = view.rotation) {
  const { width, height, resolution, scale } = view;
  if (!width || !height || !resolution) return;
  const { boxWidth, boxHeight } = viewBox(view, rotation);
  const maxResolution = Math.min(TRI_STATE.width / boxWidth, TRI_STATE.height / boxHeight);
  const minScale = maxResolution * (scale / resolution);
  // scale / resolution is constant but not to the last bit: ignore float noise.
  if (Math.abs(minScale - (view.constraints.minScale ?? 0)) > minScale * 1e-6) view.constraints.minScale = minScale;
}

// `at`: the view's zoom and rotation, or the ones a goTo is about to reach.
function limitCentre(view: MapView, at = { resolution: view.resolution, rotation: view.rotation }) {
  const { width, height } = view;
  const { resolution, rotation } = at;
  if (!width || !height || !resolution) return;
  const { boxWidth, boxHeight } = viewBox(view, rotation);
  const halfWidth = Math.min((boxWidth * resolution) / 2, TRI_STATE.width / 2);
  const halfHeight = Math.min((boxHeight * resolution) / 2, TRI_STATE.height / 2);
  const box = new Extent({
    xmin: TRI_STATE.xmin + halfWidth,
    ymin: TRI_STATE.ymin + halfHeight,
    xmax: TRI_STATE.xmax - halfWidth,
    ymax: TRI_STATE.ymax - halfHeight,
    spatialReference: TRI_STATE.spatialReference,
  });
  const current = view.constraints.geometry;
  if (!(current instanceof Extent) || !box.equals(current)) view.constraints.geometry = box;
}

// Where the view goes for a property (its outline's extent, or its point's tiny one): its centre, at the
// scale that fits the padded extent, but never closer than street zoom. Ignores rotation (rare here).
function propertyView(view: MapView, extent: Extent) {
  const fit = Math.max(extent.width / view.width, extent.height / view.height) * PROPERTY_PADDING * (view.scale / view.resolution);
  return { center: extent.center!, scale: Math.max(STREET_SCALE, fit) };
}

export function App() {
  const mapRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<MapView | null>(null);
  // The game's properties on the map (map/propertyLayer.ts), kept in sync with the game below.
  const propertyLayerRef = useRef<PropertyLayer | null>(null);
  // The map opens on the home view once the first properties are on it.
  const homedRef = useRef(false);
  const itemRefs = useRef(new Map<number, HTMLButtonElement>());
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [announcement, setAnnouncement] = useState("");
  const [leftOpen, setLeftOpen] = useState(true);
  const [rightOpen, setRightOpen] = useState(true);
  const { me: player, others: otherPlayers, properties, getProperty, actions, clock, over, mode, loadingProperties, devMarket } = useGame();
  const onlineApi = useOnline();
  // Online games run on the server: no Menu button (you leave by flipping).
  const online = mode === "online";
  // A dev game opens Offline until Play (its stored clock has no start yet).
  const notStarted = clock.startedAt === null;
  // One floating window per player. Closed windows stay mounted (hidden) so each keeps its
  // message history and dragged position. `slot` picks the starting spot; `z` is the stacking order.
  const [chats, setChats] = useState<{ name: string; open: boolean; slot: number; z: number }[]>([]);
  const zCounter = useRef(0);

  // Group chats for sitdowns that have begun; removed when the sitdown ends (Salute).
  const [sitdowns, setSitdowns] = useState<{ id: string; members: Player[]; slot: number; z: number }[]>([]);

  // One auction window per property, like chats: kept mounted (hidden) when closed so its bids survive.
  // Windows keep the property's id, not a copy, so they always show its current entry from the context.
  // `autoStart`: the /bid command opens the window with the auction already started.
  const [auctions, setAuctions] = useState<{ propertyId: number; open: boolean; slot: number; z: number; autoStart?: boolean }[]>([]);

  // Chats, sitdown group chats and auctions share the docked starting spots: take the first one no open window uses.
  const firstFreeSlot = () => {
    const used = new Set([...chats.filter((c) => c.open), ...sitdowns, ...Object.values(sitdownWins).filter((w) => w.open), ...auctions.filter((a) => a.open)].map((w) => w.slot));
    let slot = 0;
    while (used.has(slot)) slot++;
    return slot;
  };

  const openChat = (name: string) => {
    const z = ++zCounter.current;
    const slot = firstFreeSlot();
    setChats((prev) =>
      prev.some((c) => c.name === name)
        ? prev.map((c) => (c.name === name ? { ...c, open: true, z } : c))
        : [...prev, { name, open: true, slot, z }],
    );
  };
  const closeChat = (name: string) =>
    setChats((prev) => prev.map((c) => (c.name === name ? { ...c, open: false } : c)));
  const bringChatToFront = (name: string) => {
    const z = ++zCounter.current;
    setChats((prev) => prev.map((c) => (c.name === name ? { ...c, z } : c)));
  };

  // Sitdown invite windows work the same way as chats: floating, one per sitdown type, kept mounted when closed.
  const [sitdownInvites, setSitdownInvites] = useState<(SitdownRequest & { open: boolean; z: number })[]>([]);
  const callSitdown = (sitdown: SitdownRequest) => {
    const z = ++zCounter.current;
    setSitdownInvites((prev) =>
      prev.some((s) => s.id === sitdown.id)
        ? prev.map((s) => (s.id === sitdown.id ? { ...s, open: true, z } : s))
        : [...prev, { ...sitdown, open: true, z }],
    );
  };
  const closeSitdownInvite = (id: SitdownRequest["id"]) =>
    setSitdownInvites((prev) => prev.map((s) => (s.id === id ? { ...s, open: false } : s)));
  const bringSitdownInviteToFront = (id: SitdownRequest["id"]) => {
    const z = ++zCounter.current;
    setSitdownInvites((prev) => prev.map((s) => (s.id === id ? { ...s, z } : s)));
  };

  // Calls a sitdown (refused e.g. in jail) and opens its group chat. Online the server calls it and
  // its window opens from the snapshot (my_sitdowns); in a dev game it opens here.
  const startSitdown = async (members: Player[], crewOnly = false): Promise<ActionResult> => {
    const result = await actions.callSitdown(members.map((m) => m.id), crewOnly);
    if (!result.ok || online) return result;
    const z = ++zCounter.current;
    const slot = firstFreeSlot();
    setSitdowns((prev) => [...prev, { id: crypto.randomUUID(), members, slot, z }]);
    return result;
  };
  // "Begin" in an invite: start the sitdown, and close the invite if it started.
  const beginSitdown = async (inviteId: SitdownRequest["id"], members: Player[]): Promise<ActionResult> => {
    const result = await startSitdown(members, inviteId === "crew");
    if (result.ok) closeSitdownInvite(inviteId);
    return result;
  };

  // Online sitdown windows: one per sitdown I've joined (the snapshot's my_sitdowns), opened when I
  // join (or call) one, gone when it ends or I leave. `open` false = hidden for now.
  const onlineSitdowns = onlineApi?.mySitdowns ?? NO_SITDOWNS;
  const [sitdownWins, setSitdownWins] = useState<Record<string, { open: boolean; slot: number; z: number }>>({});
  useEffect(() => {
    if (!online) return;
    setSitdownWins((prev) => {
      const ids = new Set(onlineSitdowns.map((s) => s.id));
      const next: typeof prev = {};
      for (const [id, w] of Object.entries(prev)) if (ids.has(id)) next[id] = w;
      for (const s of onlineSitdowns) if (!next[s.id]) next[s.id] = { open: true, slot: firstFreeSlot(), z: ++zCounter.current };
      return next;
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [online, onlineSitdowns]);
  // A hidden sitdown window comes back when a new message arrives in it.
  const sitdownUnread = onlineApi?.social.unread;
  useEffect(() => {
    if (!sitdownUnread) return;
    setSitdownWins((prev) => {
      let next = prev;
      for (const [id, w] of Object.entries(prev)) {
        if (!w.open && (sitdownUnread[`sitdown:${id}`] ?? 0) > 0) next = { ...next, [id]: { ...w, open: true, z: ++zCounter.current } };
      }
      return next;
    });
  }, [sitdownUnread]);
  const bringOnlineSitdownToFront = (id: string) => {
    const z = ++zCounter.current;
    setSitdownWins((prev) => (prev[id] ? { ...prev, [id]: { ...prev[id]!, z } } : prev));
  };
  const endSitdown = (id: string) => setSitdowns((prev) => prev.filter((s) => s.id !== id));
  const bringSitdownToFront = (id: string) => {
    const z = ++zCounter.current;
    setSitdowns((prev) => prev.map((s) => (s.id === id ? { ...s, z } : s)));
  };

  const openAuction = (propertyId: number, autoStart?: boolean) => {
    const z = ++zCounter.current;
    const slot = firstFreeSlot();
    setAuctions((prev) =>
      prev.some((a) => a.propertyId === propertyId)
        ? prev.map((a) => (a.propertyId === propertyId ? { ...a, open: true, z, autoStart: autoStart ?? a.autoStart } : a))
        : [...prev, { propertyId, open: true, slot, z, autoStart }],
    );
  };
  const closeAuction = (id: number) =>
    setAuctions((prev) => prev.map((a) => (a.propertyId === id ? { ...a, open: false } : a)));
  const bringAuctionToFront = (id: number) => {
    const z = ++zCounter.current;
    setAuctions((prev) => prev.map((a) => (a.propertyId === id ? { ...a, z } : a)));
  };

  // Transfer-ownership window: one at a time, for the property it was opened from.
  const [transfer, setTransfer] = useState<{ propertyId: number; z: number } | null>(null);
  const openTransfer = (propertyId: number) => setTransfer({ propertyId, z: ++zCounter.current });

  // The player stats modal: one at a time, by player id (a player's ⋯ menu, an avatar in a chat).
  const [statsPlayerId, setStatsPlayerId] = useState<string | null>(null);

  // For components deep in the tree (chat commands) that open these windows.
  const uiActions: UiActions = { openChat, openAuction, openTransfer, startSitdown, openPlayerStats: setStatsPlayerId };
  const bringTransferToFront = () => setTransfer((t) => (t ? { ...t, z: ++zCounter.current } : t));

  // Scoreboard is a full-screen modal (covers everything), opened from the header.
  const [scoreboardOpen, setScoreboardOpen] = useState(false);
  // TEMPORARY: the "Properties JSON" header tab.
  const [jsonOpen, setJsonOpen] = useState(false);
  // When the game ends (time's up, or you flipped), the scoreboard opens as the final standings.
  // It can be closed to look around; the Scoreboard button reopens it.
  // Keyed on the reason: online, `over` is rebuilt on every poll, which mustn't reopen it after closing.
  const overReason = over?.reason;
  useEffect(() => {
    if (overReason) setScoreboardOpen(true);
  }, [overReason]);
  // The first-game walkthrough: opens on a first visit, until skipped or finished; How to play reopens it.
  const [guide, setGuide] = useState(initialGuide);
  // "Flip" (leave the game) asks for confirmation first.
  const [flipConfirmOpen, setFlipConfirmOpen] = useState(false);

  // All floating windows share one stacking order. zIndex uses each window's rank (not the raw
  // counter) so floating windows always stay below modals.
  const allWindowZ = [...chats, ...sitdownInvites, ...sitdowns, ...Object.values(sitdownWins), ...auctions, ...(transfer ? [transfer] : [])].map((w) => w.z);
  const stackIndex = (z: number) => 10 + allWindowZ.filter((other) => other < z).length;

  // What the map draws, for code set up once with the view (its first sync, the home view).
  const latest = useRef({ properties, meId: player.id, selectedId });
  latest.current = { properties, meId: player.id, selectedId };

  // The home view: the closest whole zoom level at which all my properties (else everyone's; none yet:
  // NYC) fit in the view with HOME_MARGIN_PX to spare, north-up. The tri-state constraints are set for
  // that view first (once, not per frame), so the current zoom's or rotation's box doesn't clamp it.
  const goHome = (animate: boolean) => {
    const view = viewRef.current;
    if (!view) return;
    const extent = propertyLayerRef.current?.homeExtent(latest.current.meId);
    if (!extent) {
      view.goTo({ center: NYC_CENTER, zoom: NYC_ZOOM, rotation: 0 }, { animate }).catch(() => {});
      return;
    }
    const fit = Math.max(extent.width / Math.max(view.width - 2 * HOME_MARGIN_PX, 1), extent.height / Math.max(view.height - 2 * HOME_MARGIN_PX, 1));
    const zoom = Math.min(view.constraints.maxZoom ?? 18, Math.floor(view.zoom + Math.log2(view.resolution / fit)));
    limitZoomOut(view, 0);
    limitCentre(view, { resolution: zoomResolution(view, zoom), rotation: 0 });
    view.goTo({ center: extent.center!, zoom, rotation: 0 }, { animate }).catch(() => {});
  };
  // The map opens on NYC, then goes home once there's something to show (properties arrive after
  // the map: fetched in dev games, with the snapshot's parcels online).
  const homeOnce = () => {
    const view = viewRef.current;
    if (homedRef.current || !view || !propertyLayerRef.current?.homeExtent(latest.current.meId)) return;
    homedRef.current = true;
    view.when(() => goHome(false)).catch(() => {});
  };

  useEffect(() => {
    if (!mapRef.current) return;
    let view: MapView | undefined;
    // React StrictMode (dev only) mounts, unmounts, then remounts. Creating the view on the
    // next tick lets that throwaway first mount cancel the timer before any MapView exists,
    // so no basemap load gets aborted ("Failed to load basemap ... AbortError").
    const timer = setTimeout(() => {
      const layer = new PropertyLayer();
      const mapView = new MapView({
        container: mapRef.current!,
        map: new ArcGISMap({ basemap: "dark-gray-vector", layers: [layer.shapes, layer.dots] }),
        center: NYC_CENTER,
        zoom: NYC_ZOOM,
        constraints: { maxZoom: 18 },
      });
      mapView.addHandles([
        // Ready and size only: never on a frame of a zoom or rotation (see limitZoomOut). `ready` because
        // the first size arrives before the view has a resolution to compute from.
        reactiveUtils.watch(
          () => [mapView.ready, mapView.width, mapView.height],
          () => {
            limitZoomOut(mapView);
            limitCentre(mapView);
          },
          { initial: true },
        ),
        // Once the view settles: the zoom-out limit and centre box for its zoom and rotation; a zoom-out
        // or rotation at an edge that went past the box (it was the old one) then glides back inside, once.
        reactiveUtils.when(
          () => mapView.stationary,
          () => {
            limitZoomOut(mapView);
            limitCentre(mapView);
            const box = mapView.constraints.geometry;
            if (box && !box.contains(mapView.center)) mapView.goTo(mapView.center).catch(() => {});
          },
        ),
        // Each property is a shape or a dot depending on its size on screen.
        reactiveUtils.watch(
          () => mapView.resolution,
          (resolution) => layer.setResolution(resolution),
          { initial: true },
        ),
      ]);
      view = mapView;
      viewRef.current = mapView;
      propertyLayerRef.current = layer;
      const { properties, meId, selectedId } = latest.current;
      layer.sync(properties, meId, selectedId);
      homeOnce();

      // Clicking a property (shape or dot) selects it, as clicking its row does; clicking where there's
      // none (blank map) deselects. Neither moves the view. ArcGIS's `click` never fires for a drag, so
      // panning keeps the selection. Esc while the map has focus deselects too.
      mapView.on("click", async (event) => {
        const { results } = await mapView.hitTest(event, { include: [layer.dots, layer.shapes] });
        const hit = results.find((r) => r.type === "graphic");
        const id = hit?.type === "graphic" ? PropertyLayer.bblOf(hit.graphic) : undefined;
        setSelectedId(id ?? null);
        if (id !== undefined) itemRefs.current.get(id)?.scrollIntoView({ block: "nearest" });
      });
      mapView.on("key-down", (event) => {
        if (event.key === "Escape") setSelectedId(null);
      });
    });
    return () => {
      clearTimeout(timer);
      if (view) {
        view.destroy();
      }
      viewRef.current = null;
      propertyLayerRef.current?.destroy();
      propertyLayerRef.current = null;
    };
  }, []);

  // Keep the map in step with the game: new / removed properties, recolours, outlines arriving, the
  // selection. The layer diffs by BBL, so a render that changed nothing redraws nothing.
  useEffect(() => {
    propertyLayerRef.current?.sync(properties, player.id, selectedId);
    homeOnce();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [properties, player.id, selectedId]);

  const selectedProperty: Property | null = (selectedId === null ? undefined : getProperty(selectedId)) ?? null;
  const transferProperty = transfer ? getProperty(transfer.propertyId) : undefined;

  // A row in the sidebar's lists: select it and bring it into view (a click on the map selects without
  // moving it). Each goTo interrupts the last one (rapid clicks), which rejects it with an AbortError.
  // goTo keeps to the tri-state constraints; no animation if the user prefers reduced motion.
  const selectFromList = (id: number) => {
    setSelectedId(id);
    const view = viewRef.current;
    const extent = propertyLayerRef.current?.extentOf(id);
    if (!view || !extent || !view.width || !view.resolution) return;
    const animate = !window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    view.goTo(propertyView(view, extent), { animate }).catch((err: unknown) => {
      if ((err as Error | undefined)?.name !== "AbortError") console.warn("Can't zoom to the property.", err);
    });
  };

  // Undo any rotation, pan or zoom: north-up again, back to the home view (around my properties as
  // they are now).
  const recenter = () => goHome(true);


  return (
    <UiActionsContext.Provider value={uiActions}>
    <div className="main-page">
      <Modal isOpen={scoreboardOpen} onClose={() => setScoreboardOpen(false)} className="modal-content-fullscreen">
        <Scoreboard players={[player, ...otherPlayers]} meId={player.id} over={over} />
      </Modal>
      <Modal isOpen={statsPlayerId !== null} onClose={() => setStatsPlayerId(null)}>
        {statsPlayerId && <PlayerStats playerId={statsPlayerId} />}
      </Modal>
      <Modal isOpen={jsonOpen} onClose={() => setJsonOpen(false)} className="modal-content-fullscreen">
        <PropertiesJson />
      </Modal>
      <Modal isOpen={flipConfirmOpen} onClose={() => setFlipConfirmOpen(false)} className="modal-content-confirm">
        <div className="confirm">
          <h2 className="confirm-title">Are you sure you want to rat out?</h2>
          <p className="confirm-text">Flipping takes you out of the game.</p>
          <div className="confirm-actions">
            {/* Cancel gets focus so an accidental Enter doesn't flip */}
            <button type="button" className="confirm-btn" onClick={() => setFlipConfirmOpen(false)} autoFocus>
              Cancel
            </button>
            <button
              type="button"
              className="confirm-btn confirm-btn-danger"
              onClick={() => {
                setFlipConfirmOpen(false);
                actions.flip(); // you're out: the final standings open
              }}
            >
              <LogOut size={15} aria-hidden="true" /> Flip
            </button>
          </div>
        </div>
      </Modal>
      {guide.open && (
        <Walkthrough
          steps={guideSteps(online, onlineApi?.penalties?.debt_limit_seconds ?? null)}
          step={guide.step}
          onStep={(step) => setGuide({ open: true, step })}
          onClose={() => setGuide(closeGuide())}
        />
      )}
      <header className="site-header">
        <div>
          <div className="site-title-row">
            <h1 className="site-title">The DiGiornos</h1>
            {/* Dev games: the DEV badge is a dropdown with Menu, the market loop and Properties JSON */}
            {!online && devMarket && <DevMenu onPropertiesJson={() => setJsonOpen(true)} market={devMarket} />}
            {/* Online dev games (no time limit, for testing with agents): a plain label */}
            {online && clock.endsAt === null && (
              <span className="dev-badge" title="Online dev game: no time limit (ends when players flip)">
                <FlaskConical size={14} aria-hidden="true" /> DEV · no time limit
              </span>
            )}
          </div>
          <p className="site-tagline">Browse properties up for auction on the map</p>
        </div>
        {/* Game controls: status, clocks, Play (a dev game before it starts), scoreboard, Flip */}
        <div className="site-actions">
          <span className={`site-status ${over ? "is-over" : notStarted ? "is-offline" : ""}`} role="status">
            <span className="site-status-dot" aria-hidden="true" /> {over ? "Game over" : notStarted ? "Offline" : "In progress"}
          </span>
          <ElapsedTime startedAt={clock.startedAt} stoppedAt={over?.at} />
          {clock.endsAt !== null && <TimeLeft endsAt={clock.endsAt} over={!!over} />}
          {!online && notStarted && (
            <button type="button" className="site-btn site-btn-play" onClick={() => actions.start()}>
              <Play size={15} aria-hidden="true" /> Play
            </button>
          )}
          {/* Online: TEMPORARY Properties JSON as its own button (dev games have it in the DEV menu) */}
          {online && (
            <button type="button" className="site-btn" onClick={() => setJsonOpen(true)} aria-haspopup="dialog">
              <Braces size={15} aria-hidden="true" /> Properties JSON
            </button>
          )}
          <button type="button" className="site-btn site-help-btn" onClick={() => setGuide(reopenGuide())} aria-haspopup="dialog">
            <CircleHelp size={15} aria-hidden="true" /> How to play
          </button>
          <button type="button" className="site-btn" onClick={() => setScoreboardOpen(true)} aria-haspopup="dialog">
            <Trophy size={15} aria-hidden="true" /> Scoreboard
          </button>
          <button
            type="button"
            className="site-btn site-btn-leave"
            onClick={() => setFlipConfirmOpen(true)}
            aria-haspopup="dialog"
            disabled={!!over || notStarted}
            title={over ? "The game is over" : notStarted ? "The game hasn't started yet" : undefined}
          >
            <LogOut size={15} aria-hidden="true" /> Flip
          </button>
        </div>
      </header>
      <div className="map-layout">
        <aside className={`sidebar sidebar-left ${leftOpen ? "open" : "closed"}`} aria-label="Left sidebar">
          <button
            className="sidebar-toggle"
            onClick={() => setLeftOpen(o => !o)}
            aria-expanded={leftOpen}
            aria-label={leftOpen ? "Collapse left sidebar" : "Expand left sidebar"}
          >
            {leftOpen ? <ChevronLeft size={18} /> : <ChevronRight size={18} />}
          </button>
          {leftOpen && 
            <div className="sidebar-content">
              <LeftSidePanel player={player} onOpenChat={openChat} onCallSitdown={callSitdown} onSelectProperty={selectFromList} />
            </div>}
        </aside>
        <div className="map-wrapper">
          <div className="map" ref={mapRef} role="region" aria-label="Map of the listed addresses" />
          <button type="button" className="map-recenter" onClick={recenter} aria-label="Recenter map" title="Recenter map">
            <LocateFixed size={18} />
          </button>
          {/* Dev games: the properties come from the backend */}
          {loadingProperties && (
            <div className="map-note" role="status">
              <p className="map-note-text">{loadingProperties.error ?? "Loading properties…"}</p>
              {loadingProperties.error && (
                <button type="button" className="site-btn" onClick={loadingProperties.retry}>
                  Try again
                </button>
              )}
            </div>
          )}
          {chats.map((c) => (
            <div
              key={c.name}
              className="chat-dock"
              hidden={!c.open}
              // Two windows side by side per row; further rows step up and right so they stay visible.
              style={{ "--chat-col": c.slot % 2, "--chat-row": Math.floor(c.slot / 2), zIndex: stackIndex(c.z) } as CSSProperties}
              onPointerDownCapture={() => bringChatToFront(c.name)}
            >
              {online ? (
                <OnlineDmWindow playerId={otherPlayers.find((p) => p.name === c.name)?.id ?? ""} visible={c.open} onClose={() => closeChat(c.name)} />
              ) : (
                <ChatBox title={c.name} player={otherPlayers.find((p) => p.name === c.name)} onClose={() => closeChat(c.name)} />
              )}
            </div>
          ))}
          {sitdowns.map((s) => (
            <div
              key={s.id}
              className="chat-dock"
              style={{ "--chat-col": s.slot % 2, "--chat-row": Math.floor(s.slot / 2), zIndex: stackIndex(s.z) } as CSSProperties}
              onPointerDownCapture={() => bringSitdownToFront(s.id)}
            >
              <GroupChatBox members={s.members} onSalute={() => endSitdown(s.id)} />
            </div>
          ))}
          {onlineSitdowns.map((s) => {
            const w = sitdownWins[s.id];
            if (!w) return null;
            return (
              <div
                key={s.id}
                className="chat-dock"
                hidden={!w.open}
                style={{ "--chat-col": w.slot % 2, "--chat-row": Math.floor(w.slot / 2), zIndex: stackIndex(w.z) } as CSSProperties}
                onPointerDownCapture={() => bringOnlineSitdownToFront(s.id)}
              >
                <OnlineSitdownWindow sitdown={s} visible={w.open} onHide={() => setSitdownWins((prev) => ({ ...prev, [s.id]: { ...w, open: false } }))} />
              </div>
            );
          })}
          {auctions.map((a) => {
            const property = getProperty(a.propertyId);
            if (!property) return null;
            return (
              <div
                key={a.propertyId}
                className="chat-dock"
                hidden={!a.open}
                style={{ "--chat-col": a.slot % 2, "--chat-row": Math.floor(a.slot / 2), zIndex: stackIndex(a.z) } as CSSProperties}
                onPointerDownCapture={() => bringAuctionToFront(a.propertyId)}
              >
                {online ? (
                  <OnlineAuctionWindow propertyId={a.propertyId} autoStart={a.autoStart} onClose={() => closeAuction(a.propertyId)} />
                ) : (
                  <AuctionBox property={property} autoStart={a.autoStart} onClose={() => closeAuction(a.propertyId)} />
                )}
              </div>
            );
          })}
          {transfer && transferProperty && (
            <div className="transfer-dock" style={{ zIndex: stackIndex(transfer.z) }} onPointerDownCapture={bringTransferToFront}>
              {/* key: switching property starts a fresh window */}
              <Transfer key={transfer.propertyId} property={transferProperty} players={otherPlayers} onClose={() => setTransfer(null)} />
            </div>
          )}
          {sitdownInvites.map((s) => (
            <div
              key={s.id}
              className="sitdown-invite-dock"
              hidden={!s.open}
              style={{ zIndex: stackIndex(s.z) }}
              onPointerDownCapture={() => bringSitdownInviteToFront(s.id)}
            >
              <Invite
                title={s.title}
                players={s.players}
                onClose={() => closeSitdownInvite(s.id)}
                onBegin={(members) => beginSitdown(s.id, members)}
              />
            </div>
          ))}
        </div>
        <aside className={`sidebar sidebar-right ${rightOpen ? "open" : "closed"}`} aria-label="Right sidebar">
          <button
            className="sidebar-toggle"
            onClick={() => setRightOpen(o => !o)}
            aria-expanded={rightOpen}
            aria-label={rightOpen ? "Collapse right sidebar" : "Expand right sidebar"}
          >
            {rightOpen ? <ChevronRight size={18} /> : <ChevronLeft size={18} />}
          </button>
          {rightOpen && 
            <div className="sidebar-content">
              <RightSidePanel property={selectedProperty} me={player} players={[player, ...otherPlayers]} onAuction={(p) => openAuction(p.id)} onTransfer={(p) => openTransfer(p.id)} />
            </div>}
        </aside>
      </div>
    </div>
    </UiActionsContext.Provider>
  );
}


export default App;

