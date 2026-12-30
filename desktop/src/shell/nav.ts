import type { ViewId } from "../lib/stores";

export interface NavPage {
  view: ViewId;
  label: string;
  icon: string;
}

export interface NavGroup {
  /** Null for the pages that stand on their own. */
  name: string | null;
  pages: NavPage[];
}

const page = (view: ViewId, label: string, icon: string): NavPage => ({ view, label, icon });

/** Every page, in the sidebar's order. The one place that names them. */
export const NAV: NavGroup[] = [
  { name: null, pages: [page("dashboard", "Overview", "gauge")] },
  { name: "To process", pages: [page("receipts", "Receipts", "receipt"), page("statements", "Statements", "file-text")] },
  { name: "Plan", pages: [page("calendar", "Calendar", "calendar"), page("goals", "Goals", "target")] },
  {
    name: "Money",
    pages: [
      page("transactions", "Transactions", "credit-card"),
      page("accounts", "Accounts", "wallet"),
      page("instruments", "Instruments", "landmark"),
      page("simulations", "Simulations", "trending-up"),
      page("fxRates", "Exchange rates", "coins"),
    ],
  },
  {
    name: "Food",
    pages: [
      page("meals", "Meals", "utensils"),
      page("foods", "Recipes", "chef-hat"),
      page("ingredients", "Ingredients", "shopping-basket"),
      page("priceComparison", "Prices", "trending-down"),
      page("products", "Products", "package"),
      page("stores", "Stores", "store"),
    ],
  },
  {
    name: "Body",
    pages: [
      page("workouts", "Workouts", "activity"),
      page("templates", "Templates", "clipboard-list"),
      page("exercises", "Exercises", "dumbbell"),
      page("bodyMetrics", "Weight", "scale"),
    ],
  },
  { name: "Library", pages: [page("notes", "Notes", "book-open"), page("urls", "Links", "link-2"), page("tags", "Tags", "tag"), page("backups", "Backups", "archive")] },
  {
    name: "AI",
    pages: [
      page("aiStrategies", "Strategies", "route"),
      page("aiSchedule", "Scheduled reading", "clock"),
      page("aiModels", "Models", "cpu"),
      page("aiTrust", "Field trust", "list-ordered"),
      page("aiErrors", "Model errors", "triangle-alert"),
    ],
  },
  {
    name: "System",
    pages: [page("history", "History", "history"), page("workflows", "Workflows", "git-fork"), page("suggestions", "Suggestions", "lightbulb")],
  },
];

/** At the bottom, apart from the groups. */
export const NAV_BOTTOM: NavPage[] = [page("settings", "Settings", "settings")];
