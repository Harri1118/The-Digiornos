import { download, type PrepareOptions } from "./parse/parseZip";

//Parcels - ZIP file: MapPLUTO 26v2 shapefile (NYC Department of City Planning)
const AddressZIPLink = "https://s-media.nyc.gov/agencies/dcp/assets/files/zip/data-tools/bytes/mappluto/nyc_mappluto_26v2_shp.zip";
// Property Valuation and Assessment Data Tax Classes 1,2,3,4", NYC Department of Finance
const TaxAddressLink = "https://data.cityofnewyork.us/resource/8y4t-faws.csv?$select=parid,easement,housenum_lo,housenum_hi,street_name,zip_code,curmkttot,curmktland,curacttot,curactland,curtxbtot&$where=year='2027'%20AND%20period=3&$limit=3000000";

const dbPath = "../db/locations.sqlite";

// Step 1: Download ZIP

// Call a download method which fetches + downloads the ZIP into data
// Step 2: Download TaxAddressLink csv
// Call a download method which fetches + downloads the CSV file into data

// Step 3: Prepare the Database, clear tmp and make a new one. define DDL

// Step 4: Prepare the DDL for the new DB

// Step 5. Make method which takes in filepaths for both ZIP and CSV. Parse
// ZIP first, create entries. Then parse CSV and match the entries to the DB entries & update.
// The ZIP is one transaction, then CSV is a separate transaction

// Step 6. Search for any blank fields. For each, find similar-ish addreses &
// then calculate avg from those entries and update the fields with an estimation.
// Fallback, it will just calculate an avg from the burrow it hails in, and also
// make the avg a 5% random margin of error.

// Step 7. Construct API to call it. 