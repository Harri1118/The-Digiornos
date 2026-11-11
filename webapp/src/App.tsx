import "@arcgis/core/assets/esri/themes/dark/main.css";
import "./index.css";
import MapView from "@arcgis/core/views/MapView";
import { useEffect, useRef, useState, type CSSProperties } from "react";
import Graphic from "@arcgis/core/Graphic";
import GraphicsLayer from "@arcgis/core/layers/GraphicsLayer";
import ArcGISMap from "@arcgis/core/Map";
import { Braces, ChevronLeft, ChevronRight, LocateFixed, LogOut, Play, Trophy } from "lucide-react";
import ElapsedTime, { TimeLeft } from "./components/elapsedTime";
import DevMenu from "./components/devMenu";
import LeftSidePanel from "./components/leftSidePanel";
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
import {CATEGORY_LABELS, sampleAddresses, type SampleAddress} from "./data/sampleAddresses";
import Point from "@arcgis/core/geometry/Point";
import SimpleMarkerSymbol from "@arcgis/core/symbols/SimpleMarkerSymbol";
import type { Property } from "./entities/property/property";
import { useGame, type ActionResult } from "./context/gameContext";
import { UiActionsContext, type UiActions } from "./context/uiActions";
import { playerPicture } from "./data/pictures";
import type { Visibility } from "./game/rules";
import type { Player } from "./entities/player/player";

const NO_SITDOWNS: Sitdown[] = [];
const markerSymbol = new SimpleMarkerSymbol({ color: "#c62828", size: 10, outline: { color: "white", width: 1.5 } });
const selectedSymbol = new SimpleMarkerSymbol({ color: "#0b57d0", size: 16, outline: { color: "white", width: 2 } });

export function App() {
  const mapRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<MapView | null>(null);
  const graphicsRef = useRef(new Map<number, Graphic>());
  const itemRefs = useRef(new Map<number, HTMLButtonElement>());
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [announcement, setAnnouncement] = useState("");
  const [leftOpen, setLeftOpen] = useState(true);
  const [rightOpen, setRightOpen] = useState(true);
  const { me: player, others: otherPlayers, getProperty, actions, clock, over, mode } = useGame();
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
  const [auctions, setAuctions] = useState<{ propertyId: number; open: boolean; slot: number; z: number; autoStart?: Visibility }[]>([]);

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

  const openAuction = (propertyId: number, autoStart?: Visibility) => {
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

  // For components deep in the tree (chat commands) that open these windows.
  const uiActions: UiActions = { openChat, openAuction, openTransfer, startSitdown };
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
  // "Flip" (leave the game) asks for confirmation first.
  const [flipConfirmOpen, setFlipConfirmOpen] = useState(false);

  // All floating windows share one stacking order. zIndex uses each window's rank (not the raw
  // counter) so floating windows always stay below modals.
  const allWindowZ = [...chats, ...sitdownInvites, ...sitdowns, ...Object.values(sitdownWins), ...auctions, ...(transfer ? [transfer] : [])].map((w) => w.z);
  const stackIndex = (z: number) => 10 + allWindowZ.filter((other) => other < z).length;

  // e.g. "Malformed · ZIP is missing its leading zero": the category alone doesn't say
// what's wrong, and the street itself usually looks fine.
function categoryLabel(a: SampleAddress) {
  const label = CATEGORY_LABELS[a.category] ?? a.category;
  return a.categoryNote ? `${label} · ${a.categoryNote}` : label;
}
    useEffect(() => {
    if (!mapRef.current) return;
    let view: MapView | undefined;
    // React StrictMode (dev only) mounts, unmounts, then remounts. Creating the view on the
    // next tick lets that throwaway first mount cancel the timer before any MapView exists,
    // so no basemap load gets aborted ("Failed to load basemap ... AbortError").
    const timer = setTimeout(() => {
      const layer = new GraphicsLayer();
      const mapView = new MapView({
        container: mapRef.current!,
        map: new ArcGISMap({ basemap: "dark-gray-vector", layers: [layer] }),
        //center: [-118.2437, 34.0522],
        zoom: 5
      });
      view = mapView;
      viewRef.current = mapView;
      const graphics = sampleAddresses.flatMap((a) =>
        a.location
          ? [
              new Graphic({
                geometry: new Point(a.location),
                symbol: markerSymbol,
                attributes: { id: a.id },
                // popupTemplate: { title: a.address, content: categoryLabel(a) },
              }),
            ]
          : [],
      );
    for (const graphic of graphics) graphicsRef.current.set(graphic.attributes.id, graphic);
    layer.addMany(graphics);
    mapView.when(() => mapView.goTo(graphics)).catch(() => {});

      // Clicking a point selects its row too, so the list and map never disagree.
      mapView.on("click", async (event) => {
        const { results } = await mapView.hitTest(event, { include: [layer] });
        const hit = results.find((r) => r.type === "graphic");
        if (hit?.type !== "graphic") return;
        const id: number = hit.graphic.attributes.id;
        setSelectedId(id);
        itemRefs.current.get(id)?.scrollIntoView({ block: "nearest" });
      });
    });
    return () => {
      clearTimeout(timer);
      if (view) {
        view.destroy();
      }
      // view.destroy();
      viewRef.current = null;
      graphicsRef.current.clear();
    };
  }, []);

  const selectedProperty: Property | null = (selectedId === null ? undefined : getProperty(selectedId)) ?? null;
  const transferProperty = transfer ? getProperty(transfer.propertyId) : undefined;

  // Undo any rotation, pan or zoom: north-up again, framed around every marker.
  const recenter = () => {
    viewRef.current
      ?.goTo({ target: [...graphicsRef.current.values()], rotation: 0 })
      .catch(() => {});
  };


  return (
    <UiActionsContext.Provider value={uiActions}>
    <div className="main-page">
      <Modal isOpen={scoreboardOpen} onClose={() => setScoreboardOpen(false)} className="modal-content-fullscreen">
        <Scoreboard players={[player, ...otherPlayers]} meId={player.id} over={over} />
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
      <header className="site-header">
        <div>
          <div className="site-title-row">
            <h1 className="site-title">The DiGiornos</h1>
            {/* Dev games: the DEV badge is a dropdown with Menu and Properties JSON */}
            {!online && <DevMenu onPropertiesJson={() => setJsonOpen(true)} />}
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
              <LeftSidePanel player={player} onOpenChat={openChat} onCallSitdown={callSitdown} onSelectProperty={setSelectedId} onOpenAuction={(id) => openAuction(id)} />
            </div>}
        </aside>
        <div className="map-wrapper">
          <div className="map" ref={mapRef} role="region" aria-label="Map of the listed addresses" />
          <button type="button" className="map-recenter" onClick={recenter} aria-label="Recenter map" title="Recenter map">
            <LocateFixed size={18} />
          </button>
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
                <ChatBox
                  title={c.name}
                  avatar={(() => {
                    const other = otherPlayers.find((p) => p.name === c.name);
                    return (other && playerPicture(other)) ?? undefined;
                  })()}
                  onClose={() => closeChat(c.name)}
                />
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

