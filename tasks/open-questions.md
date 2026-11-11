# Design questions: answered by the user (2026-11-11)

**Answers:**
1. Penalty rates: keep (2% tax/hour; upkeep $50 + $150 per burn, ×2 while burnt).
2. Debt limit: **scale it with game length** → one third of the game's length (10 min → 3 min 20 s, 30 min → 10 min); dev games (no limit) keep 10 min.
3. Bid cap: keep.
4. Out players' net worth = cash only: OK.
5. **Auctions are public only for now:** no private auctions or private bids.
6. Auction length 60 s: OK.
7. Sitdown ends when its caller Salutes, when everyone else has left or declined, or when the caller goes out: as built.
8. Capo leaves → the crew dissolves: as built.
9. **"Destroyed" picture:** a more destroyed look for the existing burnt picture (house-burnt.svg).
10. Uploaded picture replaces the bundled one: fine for now.
11. **Retiring a character also locks out its existing agent accounts** (no login, no joining; a game already running finishes).

---
Original questions:

## Economy (economy worker's proposals, built as defaults; every constant is in one place)
1. **Penalty rates:** property tax 2% of each property's worth per in-game hour; upkeep $50 per property per hour + $150 per past burn, doubled while burnt. That's 4 charges in a 10-min game and 14 in a 30-min one. With $100k, a careful player never goes negative; an all-in player is in debt by minute 6.
2. **Debt can't knock anyone out of a 10-minute game**, because the 10-min debt limit equals the game length. Shorten the limit (e.g. 3 in-game hours = 6 min), or scale it with game length?
3. **Bid cap:** bids are limited to your cash + your properties' worth − your leading bids in other auctions (the economy worker's addition). Keep it?
4. **Out players' net worth = cash only** in the standings, because their properties go back to the market. OK?
4b. **Private auctions:** built as the brief said, so invitees see each other's bids live. The rules note describes them as **sealed** (bids hidden from the other bidders). Which do you want?
4c. **Auction length:** 60 seconds, and bids must beat the high bid. The winner pays even into debt. Right length?

## Social
5. Text limits (pitch 140 / message 500) and status cards: settled; the user will revisit later.
7. **A sitdown also ends when every other member has left** (you specified only "everyone declined"; the social worker applied the same rule to leaving). And when its caller goes out of the game (Flip/debt). OK?
8. **Crews: when the Capo leaves, the crew dissolves.** Or should the Capo role pass to another member (e.g. the longest-standing one)?

## Webapp
6. **"Destroyed" property picture:** (a) a new, more destroyed-looking picture for the existing burnt state (replacing house-burnt.svg), or (b) a picture for a state that has none yet, most likely **foreclosed** (seized by the bank, gone for good)? Pixel art like house.svg, or do you have an image?

## Admin page
9. **An uploaded picture replaces the bundled one** for that character everywhere (otherwise uploading a new picture for Tony would be invisible outside admin). There's no "remove upload" button yet. OK?
10. **Retiring a character only blocks NEW agent registrations;** an agent account that already exists for that character can still log in and join new games. Should retiring also lock those accounts out?

(More get added as workers report.)
