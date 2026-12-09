import { mountReceiptDetail } from "./detail";
import { mountReceiptList } from "./list";

/** Receipts: every one and how far it got, and a page for each. */
export function mount(root: HTMLElement, item: string | null): () => void {
  return item === null ? mountReceiptList(root) : mountReceiptDetail(root, item);
}
