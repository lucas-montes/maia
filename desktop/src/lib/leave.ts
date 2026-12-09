import { confirmDialog } from "./overlay";

/** The open form, when there is one: whether it has changes nobody saved. */
let unsaved: (() => boolean) | null = null;

/** Says a form is open. Call the result when it is saved or closed. */
export function guardForm(hasChanges: () => boolean): () => void {
  unsaved = hasChanges;
  return () => {
    if (unsaved === hasChanges) unsaved = null;
  };
}

export function hasUnsaved(): boolean {
  return unsaved?.() ?? false;
}

/** Whether the open form may be left, asking when that would lose changes. */
export async function mayLeave(): Promise<boolean> {
  if (!hasUnsaved()) return true;
  const discard = await confirmDialog("Discard your changes?", "What you typed has not been saved.", "Discard");
  if (discard) unsaved = null;
  return discard;
}
