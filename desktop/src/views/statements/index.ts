import { mountStatementDetail } from "./detail";
import { mountStatementList } from "./list";

/** Statements: every dropped file and how far it got, and a page for each. */
export function mount(root: HTMLElement, item: string | null): () => void {
  return item === null ? mountStatementList(root) : mountStatementDetail(root, item);
}
