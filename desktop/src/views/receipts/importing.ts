import { api } from "../../lib/api";
import { confirmDialog } from "../../lib/overlay";
import { folderLeftovers } from "../../lib/receiptPage";
import { receiptsAtom } from "../../lib/stores";

/* Sending pictures to the server, from here or from a folder. How it goes is told
   through the store, so it goes on while the user is elsewhere. */

/** Upload → OCR poll, narrated on the view's banner. Nothing is booked:
 *
 *  One pick can carry many pictures; each is its own HTTP request (the OCR
 *  endpoint takes a single file part), so results are counted per receipt.
 *  The rows land in the shared database the moment the server accepts an
 *  upload, so the list refreshes live while parsing — the poll just watches
 *  for each receipt to reach a terminal parse state (like the phone does
 *  against `/:id/parse`); the server matches each receipt once it is read. */
export const importFiles = async (picked: File[]): Promise<void> => {
  if (picked.length === 0) return;
  receiptsAtom.set({
    ...receiptsAtom.get(),
    status: "saving",
    message: `Uploading ${plural(picked.length)}...`,
  });

  const drops = await Promise.all(
    picked.map(async (f) => ({
      name: f.name,
      data: await readReceiptFileAsDataURL(f),
    })),
  );
  const uploaded = await api.uploadReceiptFiles(drops);
  if (!uploaded.success || !uploaded.data) {
    receiptsAtom.set({
      ...receiptsAtom.get(),
      status: "error",
      message: uploaded.error ?? "Receipt upload failed",
    });
    return;
  }
  await followImport(uploaded.data);
};

/** Picks a folder, says what would be sent, and sends it once confirmed: one
 *  request per picture, so the banner can count them. */
export const importFolder = async (): Promise<void> => {
  const banner = (status: "idle" | "saving" | "error", message: string): void =>
    receiptsAtom.set({ ...receiptsAtom.get(), status, message });
  try {
    const res = await api.scanReceiptFolder();
    if (!res.success) return banner("error", res.error ?? "Could not read the folder");
    const scan = res.data;
    if (!scan) return;
    const left = folderLeftovers(scan);
    if (scan.files.length === 0) {
      return banner("idle", [`Nothing to send from ${scan.folder}`, ...left].join(" · "));
    }
    const ok = await confirmDialog(
      `Send ${plural(scan.files.length)}?`,
      [`From ${scan.folder}, subfolders included.`, ...left.map((l) => `${l}.`)].join(" "),
      "Send",
      "btn-primary",
    );
    if (!ok) return;
    const results: UploadResult[] = [];
    for (const [i, path] of scan.files.entries()) {
      banner("saving", `Uploading ${i + 1} of ${plural(scan.files.length)}...`);
      const sent = await api.uploadReceiptPath(path).catch((e) => ({ success: false, data: null, error: String(e) }));
      results.push({
        name: path.split("/").pop() ?? path,
        id: sent.success ? (sent.data ?? null) : null,
        error: sent.error ?? null,
      });
    }
    await followImport(results);
  } catch (e) {
    banner("error", `Could not import the folder: ${e}`);
  }
};

interface UploadResult {
  name: string;
  id: string | null;
  error: string | null;
}

function plural(n: number): string {
  return `${n} receipt${n !== 1 ? "s" : ""}`;
}

/** How long to wait without any receipt finishing before giving up watching.
 *  The server reads a few at a time, and one read can wait out a rate limit
 *  and try several models. */
const STALLED_MS = 300_000;

/** Watches uploaded receipts until each is read, then sums up the import. */
const followImport = async (uploads: UploadResult[]): Promise<void> => {
  const imported = uploads.filter((r) => r.id);
  const uploadFailed = uploads.filter((r) => !r.id).map((r) => `${r.name}: ${r.error}`);
  if (imported.length === 0) {
    receiptsAtom.set({
      ...receiptsAtom.get(),
      status: "error",
      message: `No receipt was imported — ${uploadFailed.join("; ")}`,
    });
    return;
  }
  const ids = imported.map((r) => r.id as string);

  // Refreshes the list without touching the banner (poll loop does the talking).
  const refreshQuiet = async (message: string): Promise<boolean> => {
    try {
      const res = await api.listReceipts();
      if (res.success && res.data) {
        const current = receiptsAtom.get();
        const selected = current.selectedId
          ? res.data.find((r) => r.id === current.selectedId) ?? null
          : null;
        // Leave the view alone when nothing moved: a folder is watched for minutes.
        if (current.message === message && JSON.stringify(current.items) === JSON.stringify(res.data)) return true;
        receiptsAtom.set({
          items: res.data,
          selectedId: selected?.id ?? null,
          status: "saving",
          message,
        });
        return true;
      }
    } catch {
      // A poll failure must not kill the import; the next tick retries.
    }
    return false;
  };

  let deadline = Date.now() + STALLED_MS;
  const unresolved = new Set(ids);
  /** Upload responses already account for every receipt; parse result is
   *  tracked here: why it was not read, null
   *  when it has a reading. One still in `unresolved` at the end ran out of time. */
  const sleep = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms));
  const parseOutcome = new Map<string, string | null>();
  while (Date.now() < deadline && unresolved.size > 0) {
    await sleep(3000);
    const message = `Parsing ${plural(unresolved.size)}...`;
    await refreshQuiet(message);
    const rows = receiptsAtom.get().items;
    for (const id of [...unresolved]) {
      const row = rows.find((r) => r.id === id);
      if (!row) continue;
      if (row.parsed || row.parseError) {
        parseOutcome.set(id, row.parsed ? null : row.parseError);
        unresolved.delete(id);
        deadline = Date.now() + STALLED_MS;
      }
    }
  }
  // Nothing is booked from a receipt: the server has matched each one that
  // parsed (store, transaction, lines) and its page shows what it did.
  await refreshQuiet("");
  const parseFailed = [...parseOutcome.entries()]
    .filter(([, err]) => err !== null)
    .map(([id, err]) => `${idShort(id)}: ${err}`);
  const notes = [
    ...(parseFailed.length ? [`${plural(parseFailed.length)} did not parse (${parseFailed.join("; ")})`] : []),
    ...(unresolved.size > 0 ? [`${plural(unresolved.size)} still parsing`] : []),
    ...(uploadFailed.length ? [`uploads failed: ${uploadFailed.join("; ")}`] : []),
  ];
  receiptsAtom.set({
    ...receiptsAtom.get(),
    status: notes.length ? "idle" : "saved",
    message: notes.length ? [`Sent ${plural(ids.length)}`, ...notes].join(" · ") : `Imported ${plural(ids.length)}; each one is matched on its page`,
  });
};

/** Short label for a receipt id in the summary line. */
function idShort(id: string): string {
  return id.slice(0, 8);
}

/** Reads a picked file as its data URL; the upload command strips the
 *  base64 wrapper. */
function readReceiptFileAsDataURL(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(reader.error ?? new Error(`could not read ${file.name}`));
    reader.readAsDataURL(file);
  });
}
