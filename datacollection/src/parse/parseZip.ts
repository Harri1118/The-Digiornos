export type PrepareState = "pending" | "downloading" | "loading" | "indexing" | "ready" | "error";

export interface PrepareProgress {
  state: PrepareState;
  done: number;
  total: number;
  message: string;
}

export interface PrepareOptions {
  dbFile: string;
  sourceUrl: string;
  // Use an already-downloaded zip instead of fetching sourceUrl (local development).
  sourceZip?: string;
  sourceQuery?: string;
  onProgress: (progress: PrepareProgress) => void;
}


export async function download(url: string, target: string, onProgress: PrepareOptions["onProgress"]){
    const response = await fetch(url);
}