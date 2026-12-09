import { atom } from "nanostores";
import type {
  CalendarTask,
  DashboardCounts,
  Exercise,
  FinanceBaseline,
  FinanceScenario,
  FxRateFilter,
  Goal,
  Note,
  Receipt,
  SavedUrl,
  SyncInfo,
  TemplateDetail,
  WorkoutDetail,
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
  | "simulations";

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

export const goalsAtom = atom<ListState<Goal>>(emptyList<Goal>());

export const notesAtom = atom<
  ListState<Note> & {
    selectedId: number | null;
    editTitle: string;
    editContent: string;
    editTags: string;
  }
>({
  ...emptyList<Note>(),
  selectedId: null,
  editTitle: "",
  editContent: "",
  editTags: "",
});

export const receiptsAtom = atom<ListState<Receipt> & { selectedId: string | null }>({
  ...emptyList<Receipt>(),
  selectedId: null,
});

export const urlsAtom = atom<ListState<SavedUrl>>(emptyList<SavedUrl>());

export const syncAtom = atom<
  ListState<any> & {
    info: SyncInfo | null;
  }
>({ items: [], status: "idle", message: "", info: null });

export const workoutsAtom = atom<{
  items: any[];
  status: Status;
  message: string;
  detailId: string | null;
  detail: WorkoutDetail | null;
  detailStatus: Status;
  detailMessage: string;
}>({
  items: [],
  status: "idle",
  message: "",
  detailId: null,
  detail: null,
  detailStatus: "idle",
  detailMessage: "",
});

export const exercisesAtom = atom<
  ListState<Exercise> & {
    filtered: Exercise[];
    search: string;
    bodyPart: string;
    equipment: string;
    hasImage: string;
    selectedId: string | null;
  }
>({
  ...emptyList<Exercise>(),
  filtered: [],
  search: "",
  bodyPart: "",
  equipment: "",
  hasImage: "",
  selectedId: null,
});

export const ingredientsAtom = atom<
  ListState<any> & { search: string; selectedId: string | null; showAddModal: boolean }
>({
  ...emptyList<any>(),
  search: "",
  selectedId: null,
  showAddModal: false,
});

export const priceComparisonAtom = atom<
  ListState<any> & { period: "week" | "month" | "year"; nutrient: string }
>({
  ...emptyList<any>(),
  period: "month",
  nutrient: "protein",
});

export const foodsAtom = atom<
  ListState<any> & {
    editorOpen: boolean;
    editingId: string | null;
    editingName: string;
    editingCookedWeight: string;
    draft: { ingredientId: string; amount: number }[];
    search: string;
  }
>({
  ...emptyList<any>(),
  editorOpen: false,
  editingId: null,
  editingName: "",
  editingCookedWeight: "",
  draft: [],
  search: "",
});

export const storesAtom = atom<ListState<any>>(emptyList<any>());

export const mealsAtom = atom<ListState<any>>(emptyList<any>());

export const bodyMetricsAtom = atom<ListState<any>>(emptyList<any>());

export const tagsAtom = atom<ListState<any>>(emptyList<any>());

export const accountsAtom = atom<ListState<any>>(emptyList<any>());

export const transactionsAtom = atom<ListState<any> & { search: string }>({
  ...emptyList<any>(),
  search: "",
});

/** Scenario id used for the always-available "no changes" reference line —
    it never collides with a real scenario id (those are UUIDs). */
export const BASELINE_PSEUDO_ID = "__baseline__";

export const simulationsAtom = atom<
  ListState<FinanceScenario> & {
    baseline: FinanceBaseline | null;
    windowMonths: number;
    /** Scenario ids selected for the overlay chart; `BASELINE_PSEUDO_ID` is
        the always-selectable "no changes" reference line. */
    selectedIds: string[];
    /** Projection results keyed by scenario id (or `BASELINE_PSEUDO_ID`). */
    projections: Record<string, { series: { month: number; netWorth: number; monthlyExpenseTotal: number }[]; summary: { endingNetWorth: number; totalNetSaved: number; finalMonthlyExpenseTotal: number } }>;
    editorOpen: boolean;
    editingId: string | null;
    editingName: string;
    editingHorizonMonths: string;
    editingIncomeDeltaMonthly: string;
    editingInflationAnnualPct: string;
    editingInvestmentReturnAnnualPct: string;
    editingCategoryOverrides: { category: string; monthlyAmount: number }[];
  }
>({
  ...emptyList<FinanceScenario>(),
  baseline: null,
  windowMonths: 12,
  selectedIds: [BASELINE_PSEUDO_ID],
  projections: {},
  editorOpen: false,
  editingId: null,
  editingName: "",
  editingHorizonMonths: "24",
  editingIncomeDeltaMonthly: "0",
  editingInflationAnnualPct: "0",
  editingInvestmentReturnAnnualPct: "0",
  editingCategoryOverrides: [],
});

/** The FX rates page's filters, kept here so they survive leaving the page.
 *  The rows themselves are paged and live in the view. */
export const fxRatesAtom = atom<{ filters: Required<Pick<FxRateFilter, "code" | "from" | "to" | "source">> }>({
  filters: { code: "", from: "", to: "", source: "" },
});

export const templatesAtom = atom<{
  items: any[];
  status: Status;
  message: string;
  editingId: string | null;
  selectedId: string | null;
  detail: TemplateDetail | null;
  detailLoading: boolean;
  exSearch: string;
}>({
  items: [],
  status: "idle",
  message: "",
  editingId: null,
  selectedId: null,
  detail: null,
  detailLoading: false,
  exSearch: "",
});

/** Media data URLs for exercise images/videos, filled lazily. */
export const exerciseImagesAtom = atom<Record<string, string>>({});
export const exerciseVideosAtom = atom<Record<string, string>>({});
