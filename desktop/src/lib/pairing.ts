import QRCode from "qrcode";
import type { SyncInfo } from "./api";

/** Where a phone reaches this server. */
export function serverUrl(info: SyncInfo): string {
  return info.lanUrl || info.localUrl;
}

/** The JSON a phone scans to pair with this server. */
export function pairingPayload(info: SyncInfo): string {
  return JSON.stringify({ url: serverUrl(info), apiKey: info.apiKey, version: 1 });
}

/** Why a phone could not use the code; null when it can. */
export function pairingProblem(info: SyncInfo): string | null {
  if (!info.apiKey) return "There is no code yet: the server has no API key.";
  if (!info.lanIp || info.lanIp === "127.0.0.1") return "This computer is not on a network, so a phone cannot reach it.";
  return null;
}

let drawn = { payload: "", image: "" };

/** The code as an image address. Empty until it is drawn, which `onReady` tells. */
export function pairingCode(info: SyncInfo, onReady: () => void): string {
  const payload = pairingPayload(info);
  if (drawn.payload === payload && drawn.image) return drawn.image;
  // The least correction gives the largest squares, and nothing covers a screen;
  // as SVG they stay even at any size and zoom.
  QRCode.toString(payload, { type: "svg", errorCorrectionLevel: "L", margin: 2 })
    .then((svg) => {
      drawn = { payload, image: `data:image/svg+xml,${encodeURIComponent(svg)}` };
      onReady();
    })
    .catch((e) => console.error("could not draw the pairing code", e));
  return "";
}
