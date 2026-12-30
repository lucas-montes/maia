import { atom } from "nanostores";
import type {
  CalendarTask,
  DashboardCounts,
  Receipt,
  SyncInfo,
} from "./api";

export type Status = "idle" | "loading" | "saving" | "saved" | "error";

export interface ListState<T> {
  items: T[];
  status: Status;
  message: string;
}

export function emptyList<T>(): ListState<T> {
  return { items: [], status: "idle", message: "" };
}

// ---- Shell / navigation ----

export type ViewId =
  | "dashboard"
  | "exercises"
  | "workouts"
  | "templates"
  | "ingredients"
  | "priceComparison"
  | "foods"
  | "stores"
  | "products"
  | "meals"
  | "bodyMetrics"
  | "calendar"
  | "receipts"
  | "notes"
  | "settings"
  | "goals"
  | "urls"
  | "tags"
  | "accounts"
  | "transactions"
  | "statements"
  | "fxRates"
  | "simulations"
  | "backups"
  | "instruments"
  | "aiStrategies"
  | "aiModels"
  | "aiTrust"
  | "aiSchedule"
  | "aiErrors"
  | "history"
  | "workflows"
  | "suggestions";

export const routeAtom = atom<ViewId>("dashboard");

export const countsAtom = atom<DashboardCounts | null>(null);

// ---- Per-domain stores ----

export type CalendarGranularity = "month" | "week" | "day";

/** Calendar view state. `selectedDate` is the anchor day for whichever grid
 *  is showing (epoch ms, local start-of-day) and survives granularity
 *  switches so drilling in/out never loses the user's place. `upNext` is
 *  computed independently of the visible range — it always looks forward
 *  from "now", regardless of which month/week/day is on screen. */
export const calendarAtom = atom<{
  granularity: CalendarGranularity;
  selectedDate: number;
  tasks: CalendarTask[];
  status: Status;
  message: string;
  upNext: CalendarTask[];
  upNextStatus: Status;
}>({
  granularity: "month",
  selectedDate: Date.now(),
  tasks: [],
  status: "idle",
  message: "",
  upNext: [],
  upNextStatus: "idle",
});

export const receiptsAtom = atom<ListState<Receipt> & { selectedId: string | null }>({
  ...emptyList<Receipt>(),
  selectedId: null,
});

export const syncAtom = atom<
  ListState<any> & {
    info: SyncInfo | null;
  }
>({ items: [], status: "idle", message: "", info: null });

export const ingredientsAtom = atom<
  ListState<any> & { search: string; selectedId: string | null; showAddModal: boolean }
>({
  ...emptyList<any>(),
  search: "",
  selectedId: null,
  showAddModal: false,
});

