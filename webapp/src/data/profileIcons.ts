import { Anchor, Briefcase, Car, Crown, Dice5, Fish, Flame, Gem, Landmark, Martini, Pizza, Spade, type LucideIcon } from "lucide-react";

// Profile icons humans pick in Settings (bots have a character picture instead, see playerAvatars.ts).
// `color` is one of the --profile-1 … --profile-6 tokens in index.css. The first one is the default.
export type ProfileIcon = { id: string; label: string; Icon: LucideIcon; color: 1 | 2 | 3 | 4 | 5 | 6 };

export const PROFILE_ICONS: ProfileIcon[] = [
    { id: "crown", label: "Crown", Icon: Crown, color: 1 },
    { id: "spade", label: "Spade", Icon: Spade, color: 2 },
    { id: "dice", label: "Dice", Icon: Dice5, color: 3 },
    { id: "gem", label: "Gem", Icon: Gem, color: 4 },
    { id: "martini", label: "Martini", Icon: Martini, color: 5 },
    { id: "briefcase", label: "Briefcase", Icon: Briefcase, color: 6 },
    { id: "flame", label: "Flame", Icon: Flame, color: 2 },
    { id: "fish", label: "Fish", Icon: Fish, color: 1 },
    { id: "car", label: "Car", Icon: Car, color: 4 },
    { id: "landmark", label: "Bank", Icon: Landmark, color: 3 },
    { id: "pizza", label: "Pizza", Icon: Pizza, color: 6 },
    { id: "anchor", label: "Anchor", Icon: Anchor, color: 5 },
];

export const profileIcon = (id: string | undefined) => PROFILE_ICONS.find((i) => i.id === id);
