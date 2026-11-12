import { HEALTH, type Property } from "@/entities/property/property";
import house from "@/assets/house.svg";
import houseEnhanced from "@/assets/house-enhanced.svg";
import houseBurnt from "@/assets/house-burnt.svg";
import multiFamilyWalkUpIntact from "@/assets/property-art/multi-family-walk-up-intact.svg";
import multiFamilyWalkUpEnhanced from "@/assets/property-art/multi-family-walk-up-enhanced.svg";
import multiFamilyWalkUpBurnt from "@/assets/property-art/multi-family-walk-up-burnt.svg";
import multiFamilyElevatorIntact from "@/assets/property-art/multi-family-elevator-intact.svg";
import multiFamilyElevatorEnhanced from "@/assets/property-art/multi-family-elevator-enhanced.svg";
import multiFamilyElevatorBurnt from "@/assets/property-art/multi-family-elevator-burnt.svg";
import mixedResidentialCommercialIntact from "@/assets/property-art/mixed-residential-commercial-intact.svg";
import mixedResidentialCommercialEnhanced from "@/assets/property-art/mixed-residential-commercial-enhanced.svg";
import mixedResidentialCommercialBurnt from "@/assets/property-art/mixed-residential-commercial-burnt.svg";
import commercialOfficeIntact from "@/assets/property-art/commercial-office-intact.svg";
import commercialOfficeEnhanced from "@/assets/property-art/commercial-office-enhanced.svg";
import commercialOfficeBurnt from "@/assets/property-art/commercial-office-burnt.svg";
import industrialManufacturingIntact from "@/assets/property-art/industrial-manufacturing-intact.svg";
import industrialManufacturingEnhanced from "@/assets/property-art/industrial-manufacturing-enhanced.svg";
import industrialManufacturingBurnt from "@/assets/property-art/industrial-manufacturing-burnt.svg";
import transportationUtilityIntact from "@/assets/property-art/transportation-utility-intact.svg";
import transportationUtilityEnhanced from "@/assets/property-art/transportation-utility-enhanced.svg";
import transportationUtilityBurnt from "@/assets/property-art/transportation-utility-burnt.svg";
import publicFacilitiesIntact from "@/assets/property-art/public-facilities-intact.svg";
import publicFacilitiesEnhanced from "@/assets/property-art/public-facilities-enhanced.svg";
import publicFacilitiesBurnt from "@/assets/property-art/public-facilities-burnt.svg";
import openSpaceRecreationIntact from "@/assets/property-art/open-space-recreation-intact.svg";
import openSpaceRecreationEnhanced from "@/assets/property-art/open-space-recreation-enhanced.svg";
import openSpaceRecreationBurnt from "@/assets/property-art/open-space-recreation-burnt.svg";
import parkingIntact from "@/assets/property-art/parking-intact.svg";
import parkingEnhanced from "@/assets/property-art/parking-enhanced.svg";
import parkingBurnt from "@/assets/property-art/parking-burnt.svg";
import vacantLandIntact from "@/assets/property-art/vacant-land-intact.svg";
import vacantLandEnhanced from "@/assets/property-art/vacant-land-enhanced.svg";
import vacantLandBurnt from "@/assets/property-art/vacant-land-burnt.svg";

// A property's picture, the one place that decides it: its type (the parcel's PropertyType, one of the
// parcel API's 11 PLUTO land-use labels) × its state. 64×64 pixel art; the house set is hand-made,
// the others are drawn by scripts/genPropertyArt.ts (see there to tweak and regenerate).
//   burnt (status DISREPAIR) or foreclosed (a foreclosure only follows a burn) → burnt,
//   Enhanced → enhanced, else intact.
// An unknown type, or no parcel yet (details null, online), shows the house.

export type PictureState = "intact" | "enhanced" | "burnt";
type ArtSet = { noun: string } & Record<PictureState, string>;

export const PROPERTY_ART: Record<string, ArtSet> = {
    "One & two family homes": { noun: "house", intact: house, enhanced: houseEnhanced, burnt: houseBurnt },
    "Multi-family walk-up": { noun: "brownstone walk-up", intact: multiFamilyWalkUpIntact, enhanced: multiFamilyWalkUpEnhanced, burnt: multiFamilyWalkUpBurnt },
    "Multi-family elevator": { noun: "apartment tower", intact: multiFamilyElevatorIntact, enhanced: multiFamilyElevatorEnhanced, burnt: multiFamilyElevatorBurnt },
    "Mixed residential + commercial": { noun: "corner bodega with apartments", intact: mixedResidentialCommercialIntact, enhanced: mixedResidentialCommercialEnhanced, burnt: mixedResidentialCommercialBurnt },
    "Commercial & office": { noun: "glass office tower", intact: commercialOfficeIntact, enhanced: commercialOfficeEnhanced, burnt: commercialOfficeBurnt },
    "Industrial & manufacturing": { noun: "factory", intact: industrialManufacturingIntact, enhanced: industrialManufacturingEnhanced, burnt: industrialManufacturingBurnt },
    "Transportation & utility": { noun: "elevated train and substation", intact: transportationUtilityIntact, enhanced: transportationUtilityEnhanced, burnt: transportationUtilityBurnt },
    "Public facilities & institutions": { noun: "public library", intact: publicFacilitiesIntact, enhanced: publicFacilitiesEnhanced, burnt: publicFacilitiesBurnt },
    "Open space & recreation": { noun: "park", intact: openSpaceRecreationIntact, enhanced: openSpaceRecreationEnhanced, burnt: openSpaceRecreationBurnt },
    "Parking": { noun: "parking lot", intact: parkingIntact, enhanced: parkingEnhanced, burnt: parkingBurnt },
    "Vacant land": { noun: "vacant lot", intact: vacantLandIntact, enhanced: vacantLandEnhanced, burnt: vacantLandBurnt },
};

const FALLBACK = PROPERTY_ART["One & two family homes"]!;

export function pictureState(property: Pick<Property, "status_health" | "foreclosed">): PictureState {
    if (property.foreclosed || property.status_health === HEALTH.DISREPAIR) return "burnt";
    return property.status_health === HEALTH.ENHANCED ? "enhanced" : "intact";
}

const ALT: Record<PictureState, (noun: string) => string> = {
    intact: (noun) => noun[0]!.toUpperCase() + noun.slice(1),
    enhanced: (noun) => `Renovated ${noun}`,
    burnt: (noun) => `Burnt ${noun}`,
};

export function propertyPicture(property: Pick<Property, "status_health" | "foreclosed" | "details">): { src: string; alt: string } {
    const art = PROPERTY_ART[property.details?.PropertyType ?? ""] ?? FALLBACK;
    const state = pictureState(property);
    return { src: art[state], alt: ALT[state](art.noun) };
}
