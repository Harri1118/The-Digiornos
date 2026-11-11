# Backend requirements: The DiGiornos

What the backend needs to support for the current webapp UI to work with real data, ordered from **most to least important**. This describes *what* is needed, not *how* to build it.

Addresses are **static**, loaded once from census data. Only per-game state changes (who owns a property, its value, its condition).

---

## P0: Foundations

1. **Accounts.** Sign up, log in, log out, and "who am I" (username, email, wins, losses).
2. **Address catalogue.** A one-time import of census addresses (with map locations), readable by the game.
3. **Create a game.** With real players, bots, or a mix. The game gets its property set, starting balances and roles.
4. **Join / list / start games.** Lobby-style: find a game, join it, start it (the start time drives the Elapsed clock).
5. **Load a game.** Everything the screen needs in one go: players, balances, statuses, properties and owners, crew, news.
6. **Real-time updates.** Players see each other's actions, bids, messages and news without reloading. This includes presence (Active / Disconnected).
7. **Server-side money.** Balances and ownership are decided by the server, so two players can't buy the same house and nobody can overspend.

## P1: Core gameplay (right panel + map)

8. **Property details.** Owner, value and condition for the selected property, plus which actions are available.
9. **Buy, Sell, Invest, Burn.** Each changes money and/or the property.
10. **Nearby properties.** Uses the player's location for "Close by properties" and the nearby discount.
11. **Auctions.** Start an auction, bid, pass, see the current high bid, and close the auction (ownership plus payment).
12. **Transfer ownership.** Give a property to another player.
13. **Flip (leave the game) and game end.** Leaving or forfeiting, detecting the winner, and recording wins and losses.

## P2: Social

14. **Social Club (crew).** Invite, accept or decline, and kick.
15. **Direct chat.** Message history and sending messages to one player.
16. **Sitdowns.** Invite players (minimum 2), start the sitdown, group chat, and Salute to end it.

## P3: Information

17. **News feed.** Recent events, the full history ("View all news"), and optionally remembering "Clear" across reloads.
18. **Scoreboard.** Every player's properties, portfolio, cash and net worth.
19. **Portfolio overview.** The player's real portfolio numbers (currently placeholders).

## P4: Nice to have

20. Profile editing, password reset, past games / match history, public player profiles.

---

## No backend needed
Sidebar collapsing, section expand/collapse, dragging / minimizing / closing windows, Cancel buttons, map recenter and zoom, the "Invite all" checkbox, and opening the Portfolio / Scoreboard / All news views (they show data loaded by the items above).

## Things to decide
- Win condition and game length.
- What Invest, Sell and Burn actually do, and their prices.
- Whether invites and transfers need the other player to accept.
- What each role (Capo, Consigliere, Made Man) is allowed to do.
- The nearby radius, and whether it uses real GPS location.
