
// True when the link's path ends with ".csv" (case-insensitive). Any query string or fragment is
// ignored, so ".../8y4t-faws.csv?$select=..." counts as a CSV. Works for URLs and plain file paths.
export function checkIfLinkIsCsv(link: string): boolean{
    let path = link.trim();
    try {
        path = new URL(path).pathname;
    } catch {
        path = path.split(/[?#]/)[0] ?? "";
    }
    return path.toLowerCase().endsWith(".csv");
}