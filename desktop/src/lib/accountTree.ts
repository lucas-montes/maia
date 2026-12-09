import type { FinanceAccount, FinanceAccountRoot } from "./api";

/** The roots a leaf may move under: the ones of its own source, and the ones
 *  with no source of their own.
 *
 *  A leaf with a provider number belongs to one institution, so it can only
 *  go under that institution's root; a leaf without one is the user's own and
 *  can go under a root of their own. The server enforces the same rule — this
 *  is what keeps the picker from offering a move it would refuse.
 */
export function rootsForLeaf(
  roots: FinanceAccountRoot[],
  leaf: FinanceAccount,
): FinanceAccountRoot[] {
  return roots.filter((root) => (root.source ?? null) === (leaf.source ?? null));
}
