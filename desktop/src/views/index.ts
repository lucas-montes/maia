import type { ViewId } from "../lib/stores";
import type { ViewModule } from "../router";

import * as dashboard from "./dashboard";
import * as calendar from "./calendar";
import * as goals from "./goals";
import * as notes from "./notes";
import * as urls from "./urls";
import * as settings from "./settings";
import * as receipts from "./receipts";
import * as exercises from "./exercises";
import * as workouts from "./workouts";
import * as templates from "./templates";
import * as ingredients from "./ingredients";
import * as priceComparison from "./priceComparison";
import * as foods from "./foods";
import * as stores from "./stores";
import * as products from "./products";
import * as meals from "./meals";
import * as bodyMetrics from "./bodyMetrics";
import * as tags from "./tags";
import * as accounts from "./accounts";
import * as transactions from "./transactions";
import * as statements from "./statements";
import * as fxRates from "./fxRates";
import * as simulations from "./simulations";
import * as backups from "./backups";
import * as instruments from "./instruments";
import { aiErrors, aiModels, aiSchedule, aiStrategies, aiTrust } from "./ai";
import * as history from "./history";
import * as workflows from "./workflows";
import * as suggestions from "./suggestions";

export const routes: Record<ViewId, ViewModule> = {
  dashboard,
  calendar,
  goals,
  notes,
  urls,
  settings,
  receipts,
  exercises,
  workouts,
  templates,
  ingredients,
  priceComparison,
  foods,
  stores,
  products,
  meals,
  bodyMetrics,
  tags,
  accounts,
  transactions,
  statements,
  fxRates,
  simulations,
  backups,
  instruments,
  aiStrategies,
  aiSchedule,
  aiModels,
  aiTrust,
  aiErrors,
  history,
  workflows,
  suggestions,
};
