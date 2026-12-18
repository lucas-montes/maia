// ignore_for_file: deprecated_member_use

// ignore: unused_import
import 'package:intl/intl.dart' as intl;
import 'app_localizations.dart';

// ignore_for_file: type=lint

/// The translations for English (`en`).
class AppLocalizationsEn extends AppLocalizations {
  AppLocalizationsEn([String locale = 'en']) : super(locale);

  @override
  String get appTitle => 'Maia';

  @override
  String get tabDashboard => 'Dashboard';

  @override
  String get tabExercise => 'Exercise';

  @override
  String get tabDiet => 'Diet';

  @override
  String get tabSettings => 'Settings';

  @override
  String get tabPlan => 'Plan';

  @override
  String get tabNotes => 'Notes';

  @override
  String get dashboardAppBar => 'Dashboard';

  @override
  String get dashboardTodayCalories => 'Today\'s Calories';

  @override
  String get dashboardLatestWorkout => 'Latest Workout';

  @override
  String get dashboardNoWorkouts => 'No completed workouts yet.';

  @override
  String get dashboardWelcomeTitle => 'Welcome to Maia';

  @override
  String get dashboardWelcomeBody =>
      'Start by adding an ingredient, a meal, or a workout.';

  @override
  String get dashboardWelcomeActionIngredients => 'Add an ingredient';

  @override
  String get dashboardWelcomeActionMeals => 'Log a meal';

  @override
  String get dashboardWelcomeActionWorkouts => 'Add a workout';

  @override
  String dashboardDurationMin(int minutes) {
    return 'Duration: $minutes min';
  }

  @override
  String dashboardCaloriesValue(String calories) {
    return '$calories kcal';
  }

  @override
  String dashboardError(String message) {
    return 'Error: $message';
  }

  @override
  String get dashboardGreetingMorning => 'Good morning';

  @override
  String get dashboardGreetingAfternoon => 'Good afternoon';

  @override
  String get dashboardGreetingEvening => 'Good evening';

  @override
  String get dashboardMacroCalories => 'Calories';

  @override
  String get dashboardMacroFiber => 'Fiber';

  @override
  String get dashboardMacroProtein => 'Protein';

  @override
  String get dashboardMacroCarbs => 'Carbs';

  @override
  String get dashboardMacroFat => 'Fat';

  @override
  String get dashboardContinueWorkout => 'Continue workout';

  @override
  String get dashboardOpenWorkout => 'Open workout';

  @override
  String get dashboardCalorieTarget => 'Daily calorie target';

  @override
  String dashboardConsumedOfTarget(String consumed, String target) {
    return '$consumed / $target kcal';
  }

  @override
  String dashboardMacroProgress(String consumed, String target) {
    return '$consumed / $target g';
  }

  @override
  String get dashboardWeightTrend => 'Weight trend';

  @override
  String get dashboardWeeklyWorkout => 'Weekly workout';

  @override
  String get dashboardVolume => 'Volume';

  @override
  String get dashboardDaysTrained => 'Days';

  @override
  String dashboardDaysTrainedValue(int count) {
    return '$count/7';
  }

  @override
  String get dashboardHoursTrained => 'Time';

  @override
  String dashboardHoursTrainedHours(Object hours) {
    return '$hours h';
  }

  @override
  String dashboardHoursTrainedMinutes(String minutes) {
    return '$minutes m';
  }

  @override
  String dashboardHoursTrainedHoursMinutes(Object hours, Object minutes) {
    return '$hours h $minutes m';
  }

  @override
  String get dashboardGoalsTitle => 'Goals';

  @override
  String get dashboardGoalsEmpty => 'No active goals';

  @override
  String get dashboardGoalsCta => 'Goals';

  @override
  String get dashboardAddTitle => 'Add';

  @override
  String get dietAddMeal => 'Meal';

  @override
  String get dietAddRecipe => 'Recipe';

  @override
  String get dietAddIngredient => 'Ingredient';

  @override
  String get dashboardMinutes => 'Minutes';

  @override
  String get dashboardUpcomingTasks => 'Upcoming tasks';

  @override
  String get dashboardNoUpcomingTasks => 'No upcoming timed tasks.';

  @override
  String dashboardSeeAllTasks(String count) {
    return 'See all $count tasks';
  }

  @override
  String get dashboardCalorieTargetEmptyTitle => 'Complete your profile';

  @override
  String get dashboardCalorieTargetEmptyBody =>
      'Add your age, gender, weight and height to see your daily calorie target.';

  @override
  String get dashboardMacroEmptyTitle => 'Complete your profile';

  @override
  String get dashboardMacroEmptyBody =>
      'Add your profile details to see macro targets.';

  @override
  String get dashboardMacroEmptyCta => 'Complete profile';

  @override
  String get dashboardWeeklyEmptyTitle => 'No workouts yet';

  @override
  String get dashboardWeeklyEmptyBody =>
      'Log your first workout or sync from server.';

  @override
  String get dashboardWeeklyEmptyCtaCreate => 'Add workout';

  @override
  String get dashboardWeeklyEmptyCtaSync => 'Sync exercises';

  @override
  String get dashboardUpcomingEmptyCta => 'Add task';

  @override
  String get dashboardLatestEmptyCta => 'Add workout';

  @override
  String get exerciseListAppBar => 'Exercises';

  @override
  String get exerciseListManageBtn => 'Manage Exercises';

  @override
  String get exerciseListSearchHint => 'Search exercises';

  @override
  String get exerciseFilterType => 'Type';

  @override
  String get exerciseFilterBodyPart => 'Body part';

  @override
  String get exerciseFilterEquipment => 'Equipment';

  @override
  String get exerciseFilterMuscle => 'Muscle';

  @override
  String exerciseFilterResults(int count) {
    return '$count exercises';
  }

  @override
  String get exerciseFilterClear => 'Clear';

  @override
  String get exerciseFilterApply => 'Apply';

  @override
  String get exerciseFilterNoResults => 'No exercises match';

  @override
  String get exerciseFilterSearchOptions => 'Search options';

  @override
  String get exerciseDetailTabHistory => 'History';

  @override
  String get exerciseDetailTabDetails => 'Details';

  @override
  String get emptyExercisesTitle => 'No exercises yet';

  @override
  String get emptyExercisesBody => 'Create exercises to plan your workouts.';

  @override
  String get emptyExercisesCta => 'Add exercise';

  @override
  String get activeWorkoutAddExercise => 'Add Exercise';

  @override
  String get activeWorkoutAddExerciseTooltip =>
      'Search and add exercises to this workout';

  @override
  String activeWorkoutPlannedSetsTitle(String exercise) {
    return 'Planned sets for $exercise';
  }

  @override
  String get activeWorkoutPlannedRepsLabel => 'Reps';

  @override
  String get activeWorkoutPlannedWeightLabel => 'Weight';

  @override
  String get activeWorkoutReorderSets => 'Reorder sets';

  @override
  String get activeWorkoutEditPlannedTitle => 'Edit planned set';

  @override
  String get commonRemove => 'Remove';

  @override
  String get activeWorkoutPrevExercise => 'Previous exercise';

  @override
  String get activeWorkoutNextExercise => 'Next exercise';

  @override
  String get activeWorkoutInThisWorkout => 'In This Workout';

  @override
  String get activeWorkoutAllExercises => 'All Exercises';

  @override
  String get activeWorkoutSearchPrompt => 'Type to search exercises';

  @override
  String get activeWorkoutExerciseNotes => 'Notes';

  @override
  String get activeWorkoutExerciseInfo => 'Exercise info';

  @override
  String get activeWorkoutExerciseNotesDialogTitle => 'Exercise notes';

  @override
  String get activeWorkoutExerciseNotesHint =>
      'Note what to repeat or change next time (sets, weight, difficulty)…';

  @override
  String get exerciseUsedTitle => 'Exercise in use';

  @override
  String exerciseUsedBody(int count) {
    return 'Used in $count workout. Delete the workout first to remove this exercise.';
  }

  @override
  String exerciseUsedBody_plural(Object count) {
    return 'Used in $count workouts. Delete the workouts first to remove this exercise.';
  }

  @override
  String get exerciseDetailAppBar => 'Exercise';

  @override
  String get exerciseDetailNotFound => 'Exercise not found.';

  @override
  String get exerciseDetailType => 'Type';

  @override
  String get exerciseDetailBodyPart => 'Body part';

  @override
  String get exerciseDetailEquipment => 'Equipment';

  @override
  String get exerciseDetailPrimaryMuscle => 'Primary muscles';

  @override
  String get exerciseDetailSecondaryMuscle => 'Secondary muscles';

  @override
  String get exerciseDetailInstructions => 'Instructions';

  @override
  String get exerciseDetailTips => 'Tips';

  @override
  String get exerciseDetailFaqs => 'FAQs';

  @override
  String get exerciseDetailKeywords => 'Keywords';

  @override
  String get exerciseDetailHistory => 'History';

  @override
  String get exerciseDetailHistoryEmpty =>
      'No history yet. Add this exercise to a workout to see your stats.';

  @override
  String get exerciseDetailBestWeight => 'Best weight';

  @override
  String get exerciseDetailBestVolume => 'Best volume';

  @override
  String get exerciseDetailBestDuration => 'Best duration';

  @override
  String get exerciseDetailTotalWorkouts => 'Workouts';

  @override
  String get exerciseDetailTotalSets => 'Sets';

  @override
  String get exerciseDetailVolumeOverTime => 'Volume over time';

  @override
  String get exerciseDetailDurationOverTime => 'Duration over time';

  @override
  String get exerciseDetailPlannedVsActual => 'Planned vs actual';

  @override
  String get exerciseDetailVolumeAdherence => 'Volume adherence';

  @override
  String get exerciseDetailSetsCompleted => 'Sets completed';

  @override
  String exerciseDetailAdherenceValue(String percent) {
    return '$percent%';
  }

  @override
  String exerciseDetailSetNumber(int number) {
    return 'Set $number';
  }

  @override
  String get exerciseDetailSetCompleted => 'Completed';

  @override
  String get exerciseDetailSetNotCompleted => 'Not completed';

  @override
  String get exerciseDetailSetEmpty => '—';

  @override
  String exerciseDetailRepsDelta(String delta) {
    return '$delta reps';
  }

  @override
  String exerciseDetailWeightDelta(String delta, String unit) {
    return '$delta $unit';
  }

  @override
  String exerciseDetailSetRest(String rest) {
    return 'rest $rest';
  }

  @override
  String exerciseDetailSetRestTook(String rest) {
    return '(took $rest)';
  }

  @override
  String get exerciseDetailTrendSame => 'same as previous workout';

  @override
  String exerciseDetailTrendDelta(String delta, String unit) {
    return '$delta $unit vs previous workout';
  }

  @override
  String get exerciseDetailPrBadge => 'New PR';

  @override
  String get exerciseDetailSetHeader => 'Set';

  @override
  String get exerciseDetailSetHeaderPlanned => 'Planned';

  @override
  String get exerciseDetailSetHeaderActual => 'Actual';

  @override
  String get exerciseDetailSetHeaderDelta => 'Δ';

  @override
  String get exerciseDetailSetHeaderRest => 'Rest';

  @override
  String get exerciseDetailWeightTrend => 'Best weight over time';

  @override
  String get exerciseDetailRepsTrend => 'Reps over time';

  @override
  String get exerciseFormNewTitle => 'New Exercise';

  @override
  String get exerciseFormEditTitle => 'Edit Exercise';

  @override
  String get exerciseFormNameLabel => 'Exercise Name';

  @override
  String get exerciseFormNameHint => 'e.g. Bench Press';

  @override
  String get exerciseFormNameRequired => 'Name is required';

  @override
  String get exerciseFormTypeLabel => 'Type';

  @override
  String get exerciseFormMetLabel => 'Energy cost (MET, optional)';

  @override
  String get exerciseFormMetHelper =>
      'Used to estimate calories. Walking is about 3.5, running about 8. Tap a preset or leave empty.';

  @override
  String get exerciseFormMetInvalid => 'Enter a number from 1 to 25';

  @override
  String get metPresetSkating => 'Skating';

  @override
  String get metPresetCycling => 'Cycling';

  @override
  String get metPresetSwimming => 'Swimming';

  @override
  String get metPresetHiking => 'Hiking';

  @override
  String get metPresetFootball => 'Football';

  @override
  String get exerciseFormSave => 'Save';

  @override
  String get exerciseFormSaving => 'Saving…';

  @override
  String get workoutListAppBar => 'Workouts';

  @override
  String get templatesTitle => 'Templates';

  @override
  String get templatesEmptyTitle => 'No templates yet';

  @override
  String get templatesEmptyBody =>
      'Create a reusable routine, or save a past workout as a template.';

  @override
  String get templatesNew => 'New template';

  @override
  String get templatesEdit => 'Edit template';

  @override
  String get templatesStartToday => 'Start today';

  @override
  String templatesExercisesCount(num count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count exercises',
      one: '1 exercise',
      zero: 'No exercises',
    );
    return '$_temp0';
  }

  @override
  String get templatesScheduleOff => 'Not scheduled';

  @override
  String get templatesScheduleDaily => 'Every day';

  @override
  String templatesScheduleWeekly(Object days) {
    return 'Weekly on $days';
  }

  @override
  String templatesScheduleInterval(Object days) {
    return 'Every $days days';
  }

  @override
  String get templatesDeleteConfirmTitle => 'Delete template?';

  @override
  String get templatesDeleteConfirmBody =>
      'The blueprint will be deleted. Workouts you already started are kept.';

  @override
  String get templatesAddSet => 'Add set';

  @override
  String get workoutListManageBtn => 'Manage Exercises';

  @override
  String get emptyWorkoutsTitle => 'No workouts yet';

  @override
  String get emptyWorkoutsBody => 'Plan your first workout and start training.';

  @override
  String get emptyWorkoutsCta => 'Add workout';

  @override
  String workoutDeleted(String name) {
    return 'Workout \"$name\" deleted';
  }

  @override
  String get workoutFormTitle => 'New Workout';

  @override
  String get workoutFormEditTitle => 'Edit Workout';

  @override
  String get workoutFormNameLabel => 'Workout Name';

  @override
  String get workoutFormNameHint => 'e.g. Morning Push';

  @override
  String get workoutFormNameRequired => 'Name is required';

  @override
  String get workoutFormDate => 'Date';

  @override
  String get workoutFormAddPlannerTask => 'Add to planner';

  @override
  String get workoutFormAddPlannerTaskSubtitle =>
      'Creates a \"do this workout\" task on the planner for this date.';

  @override
  String get workoutFormExercises => 'Exercises';

  @override
  String get workoutFormAddExercise => 'Add exercise';

  @override
  String get workoutFormRemoveSet => 'Remove set';

  @override
  String get workoutFormReorderExercises => 'Reorder exercises';

  @override
  String get workoutFormNoExercises =>
      'No exercises available. Add some first.';

  @override
  String get workoutFormSave => 'Save';

  @override
  String get workoutFormSaving => 'Saving…';

  @override
  String get workoutFormAddSet => 'Add set';

  @override
  String get workoutFormRepsLabel => 'Reps';

  @override
  String get workoutFormWeightLabel => 'kg';

  @override
  String get workoutFormDurationLabel => 'min';

  @override
  String get workoutFormDistanceLabel => 'Distance (m)';

  @override
  String get workoutFormSelectExercise => 'Select at least one exercise';

  @override
  String get workoutFormSearchHint => 'Search exercises';

  @override
  String get workoutFormRestLabel => 'Rest (min)';

  @override
  String get workoutFormSetDoneAt => 'Done at';

  @override
  String get workoutFormSetDoneAtTooltip =>
      'When this set was finished — rest is measured from here';

  @override
  String get workoutFormSetTimeEmpty => 'Set time';

  @override
  String get workoutFormSetIncomplete =>
      'Complete every added set with its values (or remove the empty set)';

  @override
  String get cardioAddDistance => 'Add distance';

  @override
  String get workoutFormRemoveExercise => 'Remove exercise';

  @override
  String workoutFormCreateExercise(Object query) {
    return 'Create new exercise “$query”';
  }

  @override
  String get workoutDetailAppBar => 'Workout';

  @override
  String get workoutDetailNotFound => 'Workout not found';

  @override
  String get workoutDetailBtnStart => 'Start';

  @override
  String get workoutDetailBtnComplete => 'Complete';

  @override
  String workoutDetailStartedAt(String time) {
    return 'Started: $time';
  }

  @override
  String get workoutDetailExercises => 'Exercises';

  @override
  String get emptyWorkoutDetailTitle => 'No exercises in this workout';

  @override
  String get emptyWorkoutDetailBody => 'Add exercises when creating a workout.';

  @override
  String get workoutDetailSetHeaderActual => 'Actual';

  @override
  String workoutDetailSetChipRest(String planned, String rest) {
    return '$planned · $rest';
  }

  @override
  String workoutDetailSetActualsTitle(int number) {
    return 'Set $number — Actuals';
  }

  @override
  String get workoutDetailActualRepsLabel => 'Actual Reps';

  @override
  String get workoutDetailActualWeightLabel => 'Actual Weight (kg)';

  @override
  String workoutDetailActualWeightLabelUnit(String unit) {
    return 'Actual Weight ($unit)';
  }

  @override
  String get workoutDetailActualDurationLabel => 'Duration (min)';

  @override
  String get workoutDetailActualDistanceLabel => 'Distance (m)';

  @override
  String workoutDetailSetCount(int count) {
    return '$count set';
  }

  @override
  String workoutDetailSetCount_plural(Object count) {
    return '$count sets';
  }

  @override
  String get ingredientListAppBar => 'Ingredients';

  @override
  String get emptyIngredientsTitle => 'No ingredients yet';

  @override
  String get emptyIngredientsBody =>
      'Add your first ingredient to start building meals.';

  @override
  String get emptyIngredientsCta => 'Add ingredient';

  @override
  String ingredientArchived(String name) {
    return 'Ingredient \"$name\" archived';
  }

  @override
  String get ingredientFormNewTitle => 'New Ingredient';

  @override
  String get ingredientFormEditTitle => 'Edit Ingredient';

  @override
  String get ingredientFormNameLabel => 'Name';

  @override
  String get ingredientFormNameHint => 'e.g. Chicken Breast';

  @override
  String get ingredientFormNameRequired => 'Name is required';

  @override
  String get ingredientFormCaloriesLabel => 'Calories (per 100g)';

  @override
  String get ingredientFormCaloriesSuffix => 'kcal';

  @override
  String get ingredientFormProteinLabel => 'Protein (per 100g)';

  @override
  String get ingredientFormProteinSuffix => 'g';

  @override
  String get ingredientFormCarbsLabel => 'Carbs (per 100g)';

  @override
  String get ingredientFormCarbsSuffix => 'g';

  @override
  String get ingredientFormFatLabel => 'Fat (per 100g)';

  @override
  String get ingredientFormFatSuffix => 'g';

  @override
  String get ingredientFormSodiumLabel => 'Sodium (per 100g)';

  @override
  String get ingredientFormSodiumSuffix => 'g';

  @override
  String get ingredientFormFiberLabel => 'Fiber (per 100g)';

  @override
  String get ingredientFormFiberSuffix => 'g';

  @override
  String get ingredientFormSugarLabel => 'Sugar (per 100g)';

  @override
  String get ingredientFormSugarSuffix => 'g';

  @override
  String ingredientFormFieldRequired(String label) {
    return '$label is required';
  }

  @override
  String ingredientFormFieldPositive(String label) {
    return '$label must be positive';
  }

  @override
  String ingredientFormFieldNonNegative(String label) {
    return '$label cannot be negative';
  }

  @override
  String mealListUnnamedMeal(String date, String time) {
    return 'Meal · $date $time';
  }

  @override
  String get foodPickerTitle => 'Add foods';

  @override
  String get foodPickerSearchHint => 'Search recipes and ingredients';

  @override
  String get foodPickerSectionRecipes => 'Recipes';

  @override
  String get foodPickerSectionIngredients => 'Single ingredients';

  @override
  String get foodPickerEmpty => 'Nothing matches your search.';

  @override
  String get foodPickerNoFoods =>
      'No foods yet. Add an ingredient to get started — every ingredient can be logged on its own.';

  @override
  String foodPickerNeedsAmount(String name) {
    return '$name needs an amount before you can save';
  }

  @override
  String foodPickerCaloriesCooked(String portion, String per100g) {
    return '$portion kcal for this portion · $per100g/100g cooked';
  }

  @override
  String mealListTotals(
    String amount,
    String protein,
    String carbs,
    String fat,
    String fiber,
  ) {
    return '$amount g  ·  P $protein  ·  C $carbs  ·  F $fat  ·  Fiber $fiber';
  }

  @override
  String get foodPickerDone => 'Done';

  @override
  String mealFormSelectedSummary(int count, String calories) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count foods selected',
      one: '1 food selected',
      zero: 'No foods selected',
    );
    return '$_temp0 · $calories kcal';
  }

  @override
  String get mealFormChooseFoods => 'Choose foods';

  @override
  String get ingredientDetailOwnFoodTitle => 'Loggable on its own';

  @override
  String get ingredientDetailOwnFoodBody =>
      'This ingredient has a matching food, so you can log it directly without making a recipe. Its nutrition is the per-100g values above.';

  @override
  String get mealListAppBar => 'Meals';

  @override
  String get mealListManageBtn => 'Manage Ingredients';

  @override
  String get emptyMealsTitle => 'No meals yet';

  @override
  String get emptyMealsBody =>
      'Log your first meal to track calories and macros.';

  @override
  String get emptyMealsCta => 'Log a meal';

  @override
  String get mealFormDeleteTitle => 'Delete this meal?';

  @override
  String get mealFormDeleteBody =>
      'It will be removed from your log and your daily totals.';

  @override
  String mealDeleted(String name) {
    return 'Meal \"$name\" deleted';
  }

  @override
  String mealListFoodCount(num count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count foods',
      one: '1 food',
      zero: 'no foods',
    );
    return '$_temp0';
  }

  @override
  String mealListCaloriesValue(String calories) {
    return '$calories kcal';
  }

  @override
  String mealListMacroFormat(
    String grams,
    String calories,
    String protein,
    String carbs,
    String fat,
  ) {
    return '${grams}g  ·  $calories kcal  ·  P ${protein}g  ·  C ${carbs}g  ·  F ${fat}g';
  }

  @override
  String get mealFormNewTitle => 'New Meal';

  @override
  String get mealFormEditTitle => 'Edit Meal';

  @override
  String get mealFormNameLabel => 'Meal Name';

  @override
  String get mealFormNameHint => 'Optional';

  @override
  String get mealFormNameOptionalHint =>
      'Leave empty and it will be labelled by its date';

  @override
  String get mealFormNameRequired => 'Name is required';

  @override
  String get mealFormDateTime => 'Date & Time';

  @override
  String get mealFormIngredients => 'Ingredients';

  @override
  String get mealFormNoIngredients =>
      'No ingredients available. Add some first.';

  @override
  String get mealFormAddIngredient => 'Add at least one ingredient with grams';

  @override
  String get foodListAppBar => 'Recipes';

  @override
  String foodListPartCount(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count ingredients',
      one: '1 ingredient',
    );
    return '$_temp0';
  }

  @override
  String get foodListUnresolved =>
      'Ingredients missing — nutrition cannot be calculated';

  @override
  String foodListCookedWeight(String grams) {
    return 'Cooked weight $grams g';
  }

  @override
  String foodListCreatedOn(String date) {
    return 'Created $date';
  }

  @override
  String foodArchived(String name) {
    return '$name archived';
  }

  @override
  String get emptyFoodsTitle => 'No recipes yet';

  @override
  String get emptyFoodsBody =>
      'Combine two or more ingredients into a food you can log in one go. Nutrition is worked out from the ingredients you add.';

  @override
  String get emptyFoodsCta => 'Create a recipe';

  @override
  String get foodFormNewTitle => 'New recipe';

  @override
  String get foodFormEditTitle => 'Edit recipe';

  @override
  String get foodFormNameLabel => 'Name';

  @override
  String get foodFormNameHint => 'e.g. Granola';

  @override
  String get foodFormNameRequired => 'Name is required';

  @override
  String get foodFormComposition => 'Ingredients';

  @override
  String get foodFormCompositionHint =>
      'Amounts are how much of each ingredient goes in. They add up to the raw batch weight.';

  @override
  String get foodFormSearchPrompt => 'Search an ingredient to add.';

  @override
  String get foodFormNoMatches => 'No ingredients match your search.';

  @override
  String get foodFormCookedWeightLabel => 'Final weight after cooking';

  @override
  String foodFormCookedWeightHint(String raw) {
    return 'Raw total $raw g. Cooking changes the weight, not the calories — per-100g is worked out from this weight.';
  }

  @override
  String get foodFormCookedWeightRequired =>
      'Enter the final weight (greater than zero).';

  @override
  String foodFormCookedYield(String percent) {
    return '$percent% of the raw weight';
  }

  @override
  String get foodFormAddPart => 'Add an ingredient';

  @override
  String get foodFormNoMoreParts => 'No more ingredients to add.';

  @override
  String get foodFormRemovePart => 'Remove ingredient';

  @override
  String get foodFormAmountLabel => 'Amount';

  @override
  String get foodFormAmountPositive => 'Amounts must be greater than zero.';

  @override
  String get foodFormNeedsParts => 'Add at least one ingredient';

  @override
  String get foodFormPreview => 'Nutrition per 100g';

  @override
  String get foodFormPreviewCooked => 'Nutrition per 100 g cooked';

  @override
  String get foodFormPreviewEmpty => 'Add an ingredient to see the nutrition.';

  @override
  String get foodFormPer100g => 'Worked out from the amounts above.';

  @override
  String foodFormRawToCooked(String raw, String cooked) {
    return 'Raw $raw g → cooked $cooked g';
  }

  @override
  String foodFormBatchCalories(String calories) {
    return '$calories kcal in the whole batch';
  }

  @override
  String foodFormBatchTotal(String total) {
    return 'Batch weighs $total';
  }

  @override
  String get foodFormSave => 'Save recipe';

  @override
  String get foodFormDuplicate => 'New batch from this recipe';

  @override
  String get foodFormSaving => 'Saving…';

  @override
  String get mealFormFoods => 'Foods';

  @override
  String get mealFormNoFoods =>
      'No foods available yet. Add ingredients first — each one becomes a food you can log on its own.';

  @override
  String get mealFormAddFood => 'Add at least one food with grams';

  @override
  String get mealFormFoodUnresolved =>
      'One of the selected foods has ingredients that are missing, so its nutrition cannot be calculated. Sync or add those ingredients first.';

  @override
  String mealFormFoodCalories(String portion, String per100g) {
    return '$portion kcal for this portion · $per100g/100g';
  }

  @override
  String get mealFormTotals => 'Meal total';

  @override
  String get mealItemEditorAmountLabel => 'Amount';

  @override
  String get mealFormGramsLabel => 'g';

  @override
  String get mealFormSave => 'Save';

  @override
  String get mealFormSaving => 'Saving…';

  @override
  String get plannerAppBar => 'Daily Plan';

  @override
  String get plannerToday => 'Today';

  @override
  String get plannerPreviousDay => 'Previous day';

  @override
  String get plannerNextDay => 'Next day';

  @override
  String get plannerAnytime => 'Anytime';

  @override
  String get plannerTimelineScheduled => 'Scheduled';

  @override
  String get emptyPlannerTitle => 'No tasks for this day';

  @override
  String get emptyPlannerBody => 'Add a task to plan your routine.';

  @override
  String get emptyPlannerCta => 'Add task';

  @override
  String get plannerTaskLabel => 'Task';

  @override
  String get plannerTaskHint => 'e.g. Morning run';

  @override
  String get plannerTaskRequired => 'Title is required';

  @override
  String get plannerTagsLabel => 'Tags';

  @override
  String get plannerTagsHint => 'Add a tag, then press + (e.g. Work, Errand)';

  @override
  String get plannerTagsAdd => 'Add tag';

  @override
  String get plannerNotesLabel => 'Notes';

  @override
  String get plannerWorkoutLabel => 'Workout (optional)';

  @override
  String get plannerWorkoutHint => 'Link a workout';

  @override
  String get plannerWorkoutNone => 'No workout';

  @override
  String get plannerLinkedWorkout => 'Open linked workout';

  @override
  String get plannerDueDateNone => 'No due date';

  @override
  String get plannerDueDateClear => 'Clear due date';

  @override
  String get plannerDueTimeNone => 'No due time';

  @override
  String get plannerDueTimeClear => 'Clear due time';

  @override
  String get plannerStartTimeLabel => 'Start time';

  @override
  String get plannerEndTimeLabel => 'End time';

  @override
  String get plannerStartTimeNone => 'No start time';

  @override
  String get plannerEndTimeNone => 'No end time';

  @override
  String get plannerStartTimeClear => 'Clear start time';

  @override
  String get plannerEndTimeClear => 'Clear end time';

  @override
  String get plannerRepeatInvalid => 'Check the repeat settings';

  @override
  String get plannerAddTask => 'New Task';

  @override
  String get plannerEditTask => 'Edit Task';

  @override
  String get plannerEditScopeTitle => 'Edit scope';

  @override
  String get plannerDeleteScopeTitle => 'Delete scope';

  @override
  String get plannerScopeBody =>
      'This task repeats. How would you like to proceed?';

  @override
  String get plannerScopeThis => 'This one only';

  @override
  String get plannerScopeFollowing => 'This and all following ones';

  @override
  String plannerDeleted(String title) {
    return 'Task \"$title\" deleted';
  }

  @override
  String plannerCancelled(String title) {
    return 'Task \"$title\" cancelled';
  }

  @override
  String get plannerCopyPrevious => 'Copy from yesterday';

  @override
  String get plannerMoreActions => 'More actions';

  @override
  String get plannerTaskCancelled => 'Cancelled';

  @override
  String get plannerActionMarkDone => 'Mark done';

  @override
  String get plannerActionCancelTask => 'Mark cancelled';

  @override
  String get plannerActionReopen => 'Reopen';

  @override
  String get plannerCarryOverLabel => 'Carry over if not done';

  @override
  String get plannerCarryOverHelp =>
      'If the day ends and this task isn\'t done, it moves to today. Turn off to mark it cancelled instead.';

  @override
  String get plannerTaskDetailAppBar => 'Task details';

  @override
  String plannerDetailUpdatedAt(String date) {
    return 'Created $date';
  }

  @override
  String plannerDetailDueDate(String date) {
    return 'Due $date';
  }

  @override
  String plannerDetailTimeRange(String start, String end) {
    return '$start – $end';
  }

  @override
  String get plannerDetailNotes => 'Notes';

  @override
  String get plannerDetailTags => 'Tags';

  @override
  String get plannerDetailRepeats => 'Repeat';

  @override
  String get plannerDetailLinkedWorkout => 'Linked workout';

  @override
  String get plannerDetailEdit => 'Edit task';

  @override
  String get plannerDetailDelete => 'Delete task';

  @override
  String get plannerDetailDeleteTitle => 'Delete task?';

  @override
  String plannerDetailDeleteBody(String title) {
    return 'This deletes the task \"$title\".';
  }

  @override
  String get plannerRepeatSummaryDaily => 'Every day';

  @override
  String plannerRepeatSummaryWeekly(String days) {
    return 'Every week on $days';
  }

  @override
  String plannerRepeatSummaryInterval(int count) {
    return 'Every $count days';
  }

  @override
  String plannerRepeatSummaryMonthly(int day) {
    return 'Monthly on day $day';
  }

  @override
  String plannerRepeatSummaryEndsDate(String date) {
    return ' · until $date';
  }

  @override
  String plannerRepeatSummaryEndsCount(int count) {
    return ' · $count occurrences';
  }

  @override
  String get plannerCopyConfirmTitle => 'Copy pending tasks?';

  @override
  String plannerCopyConfirmBody(int count) {
    return '$count pending task from yesterday will be copied to today.';
  }

  @override
  String plannerCopyConfirmBody_plural(Object count) {
    return '$count pending tasks from yesterday will be copied to today.';
  }

  @override
  String get plannerRepeatLabel => 'Repeat';

  @override
  String get plannerRepeatNone => 'Does not repeat';

  @override
  String get plannerRepeatDaily => 'Daily';

  @override
  String get plannerRepeatWeekly => 'Weekly';

  @override
  String get plannerRepeatInterval => 'Every N days';

  @override
  String get plannerRepeatMonthly => 'Monthly';

  @override
  String get plannerRepeatWeekdays => 'Repeat on';

  @override
  String get plannerRepeatEvery => 'Every';

  @override
  String get plannerRepeatDays => 'days';

  @override
  String get plannerRepeatMonthDay => 'Day of month';

  @override
  String get plannerRepeatEnds => 'Ends';

  @override
  String get plannerRepeatEndsNever => 'Never';

  @override
  String get plannerRepeatEndsOnDate => 'On date';

  @override
  String get plannerRepeatEndsAfter => 'After';

  @override
  String get plannerRepeatOccurrences => 'occurrences';

  @override
  String get notesAppBar => 'Notes';

  @override
  String get notesEmptyTitle => 'No notes yet';

  @override
  String get notesEmptyBody =>
      'Capture anything on your mind — routines, recipes, lessons from a workout. Notes are private to this device.';

  @override
  String get notesFab => 'New note';

  @override
  String get notesEditorNewTitle => 'New Note';

  @override
  String get notesEditorEditTitle => 'Edit Note';

  @override
  String get notesTitleLabel => 'Title';

  @override
  String get notesBodyLabel => 'Note';

  @override
  String get notesBodyPreviewTooltip => 'Preview';

  @override
  String get notesBodyEditTooltip => 'Edit';

  @override
  String get notesToolbarBold => 'Bold';

  @override
  String get notesToolbarItalic => 'Italic';

  @override
  String get notesToolbarHeading => 'Heading';

  @override
  String get notesToolbarList => 'List';

  @override
  String get notesTitleRequired => 'Title is required';

  @override
  String get notesSave => 'Save';

  @override
  String get notesEditing => 'Saving…';

  @override
  String get notesDelete => 'Delete note';

  @override
  String get notesDeleteConfirmTitle => 'Delete note?';

  @override
  String notesDeleteConfirmBody(Object title) {
    return '“$title” will be permanently deleted. This can’t be undone.';
  }

  @override
  String get notesVoiceRecord => 'Add voice note';

  @override
  String notesVoiceRecording(String elapsed) {
    return 'Recording $elapsed';
  }

  @override
  String get notesVoiceStopPlayback => 'Stop playback';

  @override
  String get notesVoicePlay => 'Play';

  @override
  String get notesVoiceRemove => 'Remove voice note';

  @override
  String get notesVoicePermissionDenied =>
      'Microphone permission is required to record voice notes.';

  @override
  String get notesVoiceNone => 'No voice notes yet';

  @override
  String notesVoiceClipLabel(int index) {
    return 'Clip $index';
  }

  @override
  String notesVoiceCount(int count) {
    return '$count voice note';
  }

  @override
  String notesVoiceCount_plural(Object count) {
    return '$count voice notes';
  }

  @override
  String get settingsAppBar => 'Settings';

  @override
  String get settingsProfile => 'Profile';

  @override
  String get settingsAgeLabel => 'Age (years)';

  @override
  String get settingsAgeInvalid => 'Enter an age between 0 and 120';

  @override
  String get settingsAppearance => 'Appearance';

  @override
  String get settingsThemeSystem => 'System';

  @override
  String get settingsThemeLight => 'Light';

  @override
  String get settingsThemeDark => 'Dark';

  @override
  String get settingsDarkPalette => 'Dark palette';

  @override
  String get settingsLightPalette => 'Light palette';

  @override
  String get settingsPaletteDefault => 'Default';

  @override
  String get settingsLanguage => 'Language';

  @override
  String get settingsLangEn => 'English';

  @override
  String get settingsLangFr => 'Français';

  @override
  String get settingsLangEs => 'Español';

  @override
  String get settingsLangSystem => 'System';

  @override
  String get settingsProfileSubtitle => 'Age, gender, activity and goals';

  @override
  String get settingsNotificationsSubtitle => 'Task reminders and rest alarm';

  @override
  String get settingsAppearanceLanguage => 'Appearance & Language';

  @override
  String get settingsAppearanceLanguageSubtitle => 'Theme and app language';

  @override
  String get settingsBodyWeightGoal => 'Body weight goal';

  @override
  String get settingsGoalLose => 'Lose weight';

  @override
  String get settingsGoalMaintain => 'Maintain weight';

  @override
  String get settingsGoalGain => 'Gain weight';

  @override
  String get settingsGender => 'Gender';

  @override
  String get settingsGenderMale => 'Male';

  @override
  String get settingsGenderFemale => 'Female';

  @override
  String get settingsActivityLevel => 'Activity level';

  @override
  String get settingsActivitySedentary => 'Sedentary';

  @override
  String get settingsActivityLight => 'Light';

  @override
  String get settingsActivityModerate => 'Moderate';

  @override
  String get settingsActivityActive => 'Active';

  @override
  String get settingsActivityVeryActive => 'Very active';

  @override
  String get settingsTrackBodyFat => 'Track body fat';

  @override
  String get settingsBodyFatLabel => 'Body fat (%)';

  @override
  String get settingsBodyFatInvalid =>
      'Enter a body fat percentage between 0 and 70';

  @override
  String get settingsNotifications => 'Notifications';

  @override
  String get settingsPlannerNotifications => 'Task reminders';

  @override
  String get settingsPlannerNotificationsSubtitle =>
      'Notify me about planner tasks with a due time.';

  @override
  String get settingsRestAlarmSound => 'Rest alarm sound';

  @override
  String get settingsRestAlarmVibration => 'Rest alarm vibration';

  @override
  String get settingsData => 'Data';

  @override
  String get settingsResetData => 'Reset all data';

  @override
  String get settingsAdvanced => 'Advanced';

  @override
  String get settingsAdvancedSubtitle =>
      'Planner horizon, calorie adjustment, timers';

  @override
  String get settingsPlannerHorizonLabel => 'Planner look-ahead (days)';

  @override
  String get settingsPhasesLabel => 'Phase';

  @override
  String get settingsPhasesHelp =>
      'Your calorie and macro targets follow the phase you pick. Each phase keeps its own settings.';

  @override
  String get settingsPhaseProteinLabel => 'Protein (g per kg bodyweight)';

  @override
  String get settingsPhaseProteinHelp =>
      'Body weight times this number gives your daily protein target.';

  @override
  String get settingsPhaseFatLabel => 'Fat (% of calories)';

  @override
  String get settingsPhaseFatHelp =>
      'Share of your calorie target spent on fat. Carbs get whatever is left.';

  @override
  String get settingsPhaseFiberLabel => 'Fiber (g)';

  @override
  String get settingsPhaseFiberHelp => 'Daily fiber target for this phase.';

  @override
  String get settingsSetActiveGoal => 'Set as active goal';

  @override
  String get settingsActiveGoalLabel => 'Active goal';

  @override
  String get settingsMacrosExceedWarning =>
      'Protein and fat use more calories than your target, so carbs are set to 0.';

  @override
  String get settingsBmrLabel => 'BMR';

  @override
  String get settingsTdeeLabel => 'TDEE';

  @override
  String get settingsEstimatedSuffix => 'estimated';

  @override
  String get settingsCalorieAdjustmentLabel => 'Calorie goal adjustment (kcal)';

  @override
  String get settingsDefaultRestLabel => 'Default rest between sets (min)';

  @override
  String get settingsReminderLeadLabel => 'Pre-reminder lead (min)';

  @override
  String get settingsUntimedReminderLabel => 'Untimed default (min)';

  @override
  String get settingsApiTimeoutLabel => 'Sync request timeout (s)';

  @override
  String get settingsPlannerHorizonHelp =>
      'How many days ahead recurring tasks are pre-created in the planner.';

  @override
  String get settingsCalorieAdjustmentHelp =>
      'kcal added to your daily target for this phase. Negative creates a deficit, positive a surplus.';

  @override
  String get settingsDefaultRestHelp =>
      'Prefills the rest field when adding a new set to a workout. Leave blank for none.';

  @override
  String get settingsReminderLeadHelp =>
      'Minutes before a task\'s start time when the advance notification fires.';

  @override
  String get settingsUntimedReminderHelp =>
      'Time of day for untimed task reminders, as minutes after midnight (540 = 09:00).';

  @override
  String get settingsApiTimeoutHelp =>
      'How long sync requests wait for the server before giving up.';

  @override
  String get settingsValueInvalid => 'Enter a valid non-negative number.';

  @override
  String get settingsResetDataSubtitle =>
      'Erase all workouts, meals, metrics, planner tasks and notes, and restore default settings.';

  @override
  String get settingsResetDataConfirmTitle => 'Reset all data?';

  @override
  String get settingsResetDataConfirmBody =>
      'This permanently deletes all of your data and resets your settings. This cannot be undone.';

  @override
  String get settingsResetDataConfirmAction => 'Delete everything';

  @override
  String get taskReminderDueSoon => 'Due in 30 minutes';

  @override
  String get taskReminderDueNow => 'Due now';

  @override
  String get statusCompleted => 'Completed';

  @override
  String get statusActive => 'Active';

  @override
  String get statusPending => 'Pending';

  @override
  String get exerciseTypeWeightlifting => 'Weightlifting';

  @override
  String get exerciseTypeCardio => 'Cardio';

  @override
  String get commonCancel => 'Cancel';

  @override
  String get commonAlsoDeleted => 'Also deleted';

  @override
  String commonDeleteTitle(String item) {
    return 'Delete $item?';
  }

  @override
  String commonDeleted(String item) {
    return '$item deleted';
  }

  @override
  String get commonContinue => 'Continue';

  @override
  String get commonSave => 'Save';

  @override
  String get commonEdit => 'Edit';

  @override
  String get commonUndo => 'Undo';

  @override
  String get commonOk => 'OK';

  @override
  String get commonSaving => 'Saving…';

  @override
  String get commonSearch => 'Search';

  @override
  String errorWithMessage(String message) {
    return 'Error: $message';
  }

  @override
  String errorLoadingResource(String resource, String message) {
    return 'Error loading $resource: $message';
  }

  @override
  String macroGrams(String value) {
    return '${value}g';
  }

  @override
  String macroKcal(String value) {
    return '$value kcal';
  }

  @override
  String ingredientMacroRow(
    String grams,
    String calories,
    String protein,
    String carbs,
    String fat,
  ) {
    return '${grams}g  ·  $calories kcal  ·  P ${protein}g  ·  C ${carbs}g  ·  F ${fat}g';
  }

  @override
  String ingredientNutrientSodium(String value) {
    return 'Na ${value}g';
  }

  @override
  String ingredientNutrientFiber(String value) {
    return 'Fiber ${value}g';
  }

  @override
  String ingredientNutrientSugar(String value) {
    return 'Sugar ${value}g';
  }

  @override
  String get ingredientFormBrandLabel => 'Brand';

  @override
  String get ingredientFormBarcodeLabel => 'Barcode';

  @override
  String get ingredientFormScanTile => 'Scan barcode';

  @override
  String get ingredientFormScanning => 'Scanning…';

  @override
  String get ingredientFormPicturesSection => 'Pictures';

  @override
  String get ingredientFormAddPicture => 'Add picture';

  @override
  String get ingredientDetailPricesTitle => 'Prices';

  @override
  String get ingredientDetailNoPrices => 'No prices recorded yet.';

  @override
  String ingredientDetailCostPerKg(String value) {
    return '$value /kg';
  }

  @override
  String get ingredientPriceAdd => 'Add price';

  @override
  String get ingredientPriceEdit => 'Edit price';

  @override
  String get ingredientPriceStoreLabel => 'Store';

  @override
  String get ingredientPriceAmountLabel => 'Price';

  @override
  String get ingredientPriceGramsLabel => 'Package size';

  @override
  String get ingredientPriceSourceUrlLabel => 'Source URL (optional)';

  @override
  String get ingredientPriceHistoryTitle => 'Price history';

  @override
  String get ingredientDetailManageStores => 'Manage stores';

  @override
  String get storeManagerTitle => 'Stores';

  @override
  String get storeManagerEmpty =>
      'No stores yet. Add one to start tracking prices.';

  @override
  String get storeManagerAddTile => 'Add store';

  @override
  String get storeNameLabel => 'Store name';

  @override
  String get storeNameRequired => 'Name is required';

  @override
  String get settingsFxAutoRefresh => 'Auto-refresh rates';

  @override
  String get settingsFxAutoRefreshSubtitle =>
      'Fetches exchange rates in the background';

  @override
  String get settingsFxRefreshInterval => 'Refresh interval';

  @override
  String get settingsSyncServer => 'Sync server';

  @override
  String get settingsSyncServerHint =>
      'Point this at your sync server to pull exercises, ingredients and currencies. Leave empty to disable sync.';

  @override
  String get syncExercisesTooltip => 'Sync exercises';

  @override
  String get syncIngredientsTooltip => 'Sync ingredients';

  @override
  String get syncPushIngredientTooltip => 'Push to shared catalogue';

  @override
  String get syncServerNotConfigured => 'Sync server URL is not configured';

  @override
  String get syncAll => 'Sync all';

  @override
  String get syncSelect => 'Select…';

  @override
  String get selectServerExercises => 'Select server exercises';

  @override
  String get exerciseImportFromServer => 'Import from server…';

  @override
  String get exerciseRemoveFromPhone => 'Remove from phone…';

  @override
  String get exerciseRemoveTitle => 'Remove from phone';

  @override
  String get exerciseRemoveNothing =>
      'Nothing to remove: every exercise here is used by a workout or template.';

  @override
  String get exerciseRemoveUnused => 'Remove unused exercises';

  @override
  String exerciseRemoveUnusedConfirm(int count) {
    return 'Remove $count exercises you have not used in any workout or template? They stay on the server and can be imported again.';
  }

  @override
  String get exerciseUsedInTemplate =>
      'Used in a workout template. Remove it from the template first.';

  @override
  String exerciseRemovedCount(int count) {
    return 'Removed from phone: $count. They stay on the server.';
  }

  @override
  String get selectServerIngredients => 'Select server ingredients';

  @override
  String get syncNothingNew =>
      'Nothing new on the server — everything is already imported';

  @override
  String get ingredientListSearchHint => 'Search ingredients';

  @override
  String get refreshList => 'Refresh list';

  @override
  String get syncServerUnreachable =>
      'Server not reachable — check the URL/key or increase the timeout in Settings';

  @override
  String get pushAllDataTooltip =>
      'Upload all local data to the server (one-way)';

  @override
  String get exportServerTooltip =>
      'Upload a full backup of your local data to the server';

  @override
  String get importServerTooltip =>
      'Replace your local data with the server\'s copy';

  @override
  String get importFailed => 'Import failed';

  @override
  String get exportFailed => 'Export failed';

  @override
  String get settingsPlanner => 'Planner';

  @override
  String get settingsPlannerSubtitle => 'Workouts, tasks and goals';

  @override
  String get settingsNutrition => 'Nutrition';

  @override
  String get settingsNutritionSubtitle => 'Units and calorie targets';

  @override
  String get settingsBudgetCurrencySubtitle =>
      'Base currency and exchange rates';

  @override
  String get settingsUnits => 'Units';

  @override
  String get settingsWeightUnitLabel => 'Weight';

  @override
  String get settingsLengthUnitLabel => 'Height';

  @override
  String get settingsExportDb => 'Export backup';

  @override
  String get settingsExportDbSubtitle =>
      'Share a compressed JSON backup of all your data';

  @override
  String get settingsReplayPrefillLabel =>
      'When replaying a workout, prefill sets from';

  @override
  String get settingsReplayPrefillActuals => 'Previous actuals';

  @override
  String get settingsReplayPrefillPlanned => 'Planned values';

  @override
  String get workoutSummaryDoAgain => 'Do again';

  @override
  String get workoutActionReplay => 'Replay';

  @override
  String get workoutActionDuplicate => 'Duplicate';

  @override
  String workoutDetailPlannedSetReps(String reps, String weight, String unit) {
    return '$reps × $weight $unit';
  }

  @override
  String workoutDetailPlannedSetDuration(String minutes) {
    return '$minutes min';
  }

  @override
  String get workoutDetailPlannedSetEmpty => '—';

  @override
  String workoutDetailPlannedSetRest(Object planned, Object rest) {
    return '$planned · rest $rest';
  }

  @override
  String workoutDetailActualSetReps(String reps, String weight, String unit) {
    return '$reps × $weight $unit';
  }

  @override
  String workoutDetailActualSetWeight(String weight, String unit) {
    return '$weight $unit';
  }

  @override
  String workoutDetailActualSetDuration(String reps) {
    return '$reps min';
  }

  @override
  String workoutDetailActualSetDistance(String distance) {
    return '$distance m';
  }

  @override
  String workoutDetailActualSetTime(String value, String time) {
    return '$value · $time';
  }

  @override
  String get workoutDetailActualSetEmpty => '—';

  @override
  String get bodyMetricsTitle => 'Body Metrics';

  @override
  String get bodyMetricsAddWeight => 'Add weight';

  @override
  String get bodyMetricsAddHeight => 'Add height';

  @override
  String get bodyMetricsWeightLabel => 'Weight (kg)';

  @override
  String get bodyMetricsHeightLabel => 'Height (cm)';

  @override
  String get bodyMetricsDialogWeightTitle => 'New weight entry';

  @override
  String get bodyMetricsDialogHeightTitle => 'New height entry';

  @override
  String get bodyMetricsValueRequired => 'Enter a value';

  @override
  String get bodyMetricsValuePositive => 'Value must be greater than 0';

  @override
  String get bodyMetricsEmptyWeight => 'No weight entries yet.';

  @override
  String get bodyMetricsEmptyHeight => 'No height entries yet.';

  @override
  String bodyMetricsLatestWeight(String value, String unit) {
    return 'Latest: $value $unit';
  }

  @override
  String bodyMetricsLatestHeight(String value, String unit) {
    return 'Latest: $value $unit';
  }

  @override
  String bodyMetricsValueKg(String value, String unit) {
    return '$value $unit';
  }

  @override
  String bodyMetricsValueCm(String value) {
    return '$value cm';
  }

  @override
  String bodyMetricsGoal(String goal) {
    return 'Goal: $goal';
  }

  @override
  String get restTimerTitle => 'Rest timer';

  @override
  String get restTimerCancel => 'Cancel rest';

  @override
  String restTimerMinutes(int minutes) {
    return '$minutes min';
  }

  @override
  String get activeWorkoutElapsedLabel => 'Elapsed';

  @override
  String get activeWorkoutRestLabel => 'Rest';

  @override
  String get activeWorkoutResume => 'Resume';

  @override
  String get restAlarmTitle => 'Rest is over';

  @override
  String get restAlarmBody => 'Your planned rest is complete.';

  @override
  String restAlarmBodyWithDuration(String duration) {
    return 'Your planned rest of $duration is complete.';
  }

  @override
  String get workoutSummaryAppBar => 'Summary';

  @override
  String get workoutSummaryEdit => 'Edit workout';

  @override
  String workoutSummarySetLabel(int number) {
    return 'Set $number';
  }

  @override
  String workoutSummarySetRest(String rest) {
    return 'rest $rest';
  }

  @override
  String get workoutSummaryDone => 'Done';

  @override
  String get workoutSummaryDurationLabel => 'Duration';

  @override
  String get workoutSummaryEnergyLabel => 'Estimated energy';

  @override
  String workoutSummaryEnergyValue(int kcal) {
    return '~$kcal kcal';
  }

  @override
  String workoutSummaryEnergyNotCounted(String names) {
    return 'Not counted: $names';
  }

  @override
  String get workoutSummaryAvgRest => 'Average rest';

  @override
  String get workoutSummaryVolume => 'Volume';

  @override
  String get workoutSummaryMaxWeight => 'Max weight';

  @override
  String get workoutSummaryTotalReps => 'Total reps';

  @override
  String get workoutSummaryTotalDuration => 'Total duration';

  @override
  String get workoutSummaryTotalDistance => 'Total distance';

  @override
  String workoutSummaryValueKg(String value, String unit) {
    return '$value $unit';
  }

  @override
  String workoutSummaryDistanceValue(String distance) {
    return '$distance m';
  }

  @override
  String settingsRateRow(String target, num rate, String base) {
    return '$base → $target: $rate';
  }

  @override
  String settingsRateInverse(String base, String rate, String code) {
    return '1 $base = $rate $code';
  }

  @override
  String settingsRateUpdated(String date) {
    return 'Updated $date';
  }

  @override
  String transactionRateUsed(String rate, String base, String code) {
    return 'converted at $rate $base per $code';
  }

  @override
  String accountDeleteBlockedBody(int count) {
    return 'This account is used by $count transaction(s) and cannot be deleted.';
  }

  @override
  String get accountDeleteBlockedTitle => 'Account in use';

  @override
  String accountDeleteConfirmBody(String name) {
    return 'Deleting account \'$name\' will also delete its transactions and receipts.';
  }

  @override
  String get accountDeleteConfirmTitle => 'Delete account?';

  @override
  String get accountFormEditTitle => 'Edit account';

  @override
  String get accountFormNameLabel => 'Name';

  @override
  String get accountFormNameRequired => 'Enter a name';

  @override
  String get accountFormNewTitle => 'New account';

  @override
  String get accountFormOpeningHelper =>
      'How much was already in this account when you started tracking it. Leave 0 if you are not sure.';

  @override
  String get accountFormIntro => 'Track a wallet, bank account, or card.';

  @override
  String get accountFormNoteLabel => 'Account Form Note Label';

  @override
  String get accountFormOpeningLabel => 'Starting balance';

  @override
  String get accountFormTypeLabel => 'Type';

  @override
  String accountOpeningLabel(String value) {
    return 'Starting balance: $value';
  }

  @override
  String get accountReceipts => 'Receipts';

  @override
  String get accountTransactions => 'Transactions';

  @override
  String get accountTypeBank => 'Bank account';

  @override
  String get accountTypeCash => 'Cash';

  @override
  String get accountTypeCredit => 'Credit card';

  @override
  String get accountTypeInvestment => 'Investment';

  @override
  String get accountTypeOther => 'Other';

  @override
  String get accountTypeSavings => 'Savings';

  @override
  String get accountTypeSecurities => 'Securities';

  @override
  String get budgetAccounts => 'Accounts';

  @override
  String get budgetAdd => 'Budget Add';

  @override
  String get budgetEmptyBody => 'Budget Empty Body';

  @override
  String get budgetEmptyTitle => 'Budget Empty Title';

  @override
  String get budgetFabAccount => 'Budget Fab Account';

  @override
  String get budgetFabExpense => 'Budget Fab Expense';

  @override
  String get budgetFabIncome => 'Budget Fab Income';

  @override
  String get budgetFabTransfer => 'Budget Fab Transfer';

  @override
  String get budgetMonthExpense => 'Expenses this month';

  @override
  String get budgetMonthIncome => 'Income this month';

  @override
  String get budgetNoReceipts => 'No receipts yet';

  @override
  String get budgetNoTransactions => 'No transactions yet';

  @override
  String budgetPendingReceipts(int count) {
    return '$count receipt(s) awaiting review';
  }

  @override
  String get budgetRecentTransactions => 'Recent transactions';

  @override
  String get budgetThisMonth => 'Budget This Month';

  @override
  String get budgetViewAll => 'View all';

  @override
  String get commonDelete => 'Delete';

  @override
  String get receiptAppBar => 'Receipt';

  @override
  String get receiptCreateDraft => 'Create draft';

  @override
  String get receiptDeleteConfirmBody => 'Delete this receipt?';

  @override
  String get receiptDeleteConfirmTitle => 'Delete receipt?';

  @override
  String get receiptEmptyBody =>
      'No receipts yet. Take a photo of a receipt to start tracking.';

  @override
  String get receiptListAppBar => 'Receipts';

  @override
  String get receiptNotFound => 'Receipt not found';

  @override
  String get receiptNotParsed => 'Not parsed yet';

  @override
  String get receiptParsed => 'Parsed';

  @override
  String get receiptParsing => 'Parsing receipt…';

  @override
  String get receiptParsedData => 'Parsed data';

  @override
  String get receiptPickGallery => 'From gallery';

  @override
  String get receiptReviewDraft => 'Review draft';

  @override
  String receiptStatusLabel(String status) {
    return '$status';
  }

  @override
  String receiptStatusShort(String status) {
    return '$status';
  }

  @override
  String get receiptTakePhoto => 'Take photo';

  @override
  String get receiptUpload => 'Upload';

  @override
  String get settingsCurrencyBudget => 'Budget currency';

  @override
  String get settingsFxRates => 'Exchange rates';

  @override
  String get settingsFxRatesEmpty => 'No exchange rates configured';

  @override
  String get settingsFxRefresh => 'Refresh rates';

  @override
  String get transactionAmountInvalid => 'Enter a valid amount';

  @override
  String get transactionCategoryLabel => 'Category';

  @override
  String transactionConvertedLabel(String amount) {
    return '≈ $amount in base currency';
  }

  @override
  String get transactionDraft => 'Draft';

  @override
  String get transactionDraftHint =>
      'Draft from a scanned receipt — check the details before saving';

  @override
  String get transactionHasReceipt => 'Receipt attached';

  @override
  String get transactionListAppBar => 'Transactions';

  @override
  String get transactionTypeExpense => 'Expense';

  @override
  String get transactionTypeIncome => 'Income';

  @override
  String get transactionTypeTransfer => 'Transfer';

  @override
  String get budgetAppBar => 'Budget';

  @override
  String get budgetSubtitle => 'Accounts, transactions and receipts';

  @override
  String get budgetTotalBalance => 'Total balance';

  @override
  String get budgetNetWorth => 'Net worth';

  @override
  String get budgetIncomeLabel => 'Income';

  @override
  String get budgetExpenseLabel => 'Expense';

  @override
  String get budgetEmptyAccounts =>
      'No accounts yet. They come from the server: pull Budget in Sync to fetch them.';

  @override
  String get budgetAddAccount => 'Add account';

  @override
  String get budgetAddTransaction => 'Add transaction';

  @override
  String get accountFormTitleNew => 'New account';

  @override
  String get accountFormTitleEdit => 'Edit account';

  @override
  String get accountNameLabel => 'Name';

  @override
  String get accountTypeLabel => 'Type';

  @override
  String get accountCurrencyLabel => 'Currency';

  @override
  String get accountInitialBalanceLabel => 'Initial balance';

  @override
  String get accountSave => 'Save';

  @override
  String get accountDetailTitle => 'Account';

  @override
  String get accountDelete => 'Delete account';

  @override
  String get accountTransactionsTitle => 'Transactions';

  @override
  String get accountBalanceLabel => 'Balance';

  @override
  String get accountEdit => 'Edit';

  @override
  String get transactionFormNewExpenseTitle => 'New expense';

  @override
  String get transactionFormNewIncomeTitle => 'New income';

  @override
  String get transactionFormTransferTitle => 'Transfer';

  @override
  String get transactionFormEditTitle => 'Edit transaction';

  @override
  String get transactionTypeLabel => 'Type';

  @override
  String get transactionAmountLabel => 'Amount';

  @override
  String get transactionCurrencyLabel => 'Currency';

  @override
  String get transactionDateLabel => 'Date';

  @override
  String get transactionNoteLabel => 'Note';

  @override
  String get transactionAccountLabel => 'Account';

  @override
  String get transactionToAccountLabel => 'To account';

  @override
  String get transactionReceiptLabel => 'Receipt';

  @override
  String get transactionSave => 'Save';

  @override
  String get transactionDelete => 'Delete';

  @override
  String get transactionDraftBadge => 'Draft';

  @override
  String get transactionConfirmDraft => 'Confirm';

  @override
  String get transactionTransferSameAccount =>
      'Transfer needs two different accounts.';

  @override
  String get transactionAccountRequired => 'An account is required.';

  @override
  String get transactionTransferAccountsRequired =>
      'Both accounts are required for a transfer.';

  @override
  String get transactionAmountPositive => 'Amount must be greater than zero.';

  @override
  String get receiptListTitle => 'Receipts';

  @override
  String get receiptCapture => 'Capture receipt';

  @override
  String get receiptCaptureStandalone => 'Standalone receipt';

  @override
  String get receiptUploadError => 'Failed to upload receipt';

  @override
  String get receiptViewTitle => 'Receipt';

  @override
  String get receiptStatusLocal => 'Local';

  @override
  String get receiptStatusUploading => 'Uploading';

  @override
  String get receiptStatusUploaded => 'Uploaded';

  @override
  String get receiptStatusError => 'Error';

  @override
  String get receiptAttach => 'Attach to transaction';

  @override
  String get receiptChooseSource => 'Choose source';

  @override
  String get receiptFromCamera => 'Camera';

  @override
  String get receiptFromGallery => 'Gallery';

  @override
  String get commonRetry => 'Retry';

  @override
  String get settingsBaseCurrency => 'Base currency';

  @override
  String get settingsCategoryFx => 'Exchange rates';

  @override
  String get settingsRefreshRates => 'Refresh rates';

  @override
  String get settingsEditRate => 'Edit rate';

  @override
  String settingsRateBase(Object base) {
    return 'Per 1 $base';
  }

  @override
  String get settingsRateInvalid => 'Enter a positive rate.';

  @override
  String get tabBudget => 'Budget';

  @override
  String get plannerViewDay => 'Day view';

  @override
  String get plannerViewWeek => 'Week view';

  @override
  String get plannerViewMonth => 'Month view';

  @override
  String get plannerGoToday => 'Go to today';

  @override
  String get goalLinkTask => 'Link task';

  @override
  String get goalUnlinkTask => 'Unlink task';

  @override
  String get goalSearchTasksHint => 'Search tasks…';

  @override
  String get linkGoal => 'Link goal';

  @override
  String get unlinkGoal => 'Unlink goal';

  @override
  String get linkNote => 'Link note';

  @override
  String get unlinkNote => 'Unlink note';

  @override
  String get plannerViewGoals => 'Goals view';

  @override
  String get plannerModeTimeline => 'Timeline';

  @override
  String get plannerModeInitiatives => 'Initiatives';

  @override
  String get prioritiesTitle => 'Tags';

  @override
  String get prioritiesManage => 'Manage tags';

  @override
  String get prioritiesAdd => 'Add tag';

  @override
  String get prioritiesRename => 'Rename tag';

  @override
  String get prioritiesNameLabel => 'Name';

  @override
  String get prioritiesNameRequired => 'Enter a name';

  @override
  String get prioritiesAlreadyExists => 'A tag with this name already exists.';

  @override
  String get prioritiesColor => 'Color';

  @override
  String get prioritiesDeleteConfirmTitle => 'Delete tag?';

  @override
  String prioritiesDeleteConfirmBody(num count, Object name) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count items',
      zero: 'no items',
    );
    return '“$name” will be removed from $_temp0.';
  }

  @override
  String get prioritiesEmpty =>
      'No tags yet. Create one to start organizing your goals, tasks and notes.';

  @override
  String prioritiesUsageCount(num count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count items',
      one: '1 item',
      zero: 'unused',
    );
    return '$_temp0';
  }

  @override
  String get tagsFilterAll => 'All';

  @override
  String get initiativesEmptyAllTitle => 'No goals yet';

  @override
  String get initiativesEmptyAll => 'Create a goal to aim at an outcome.';

  @override
  String get initiativesEmptyFilterTitle => 'No matching initiatives';

  @override
  String get initiativesEmptyFilter => 'No goals carry the selected tags.';

  @override
  String get goalsNew => 'New goal';

  @override
  String get goalsEdit => 'Edit goal';

  @override
  String get goalsMissing => 'Goal not found.';

  @override
  String get goalsFormTitleLabel => 'Goal';

  @override
  String get goalsFormTitleHint => 'e.g. Run a 10k race';

  @override
  String get goalsFormTitleRequired => 'Enter a goal';

  @override
  String get goalsFormDescriptionLabel => 'Description';

  @override
  String get goalsFormStartLabel => 'Start date';

  @override
  String get goalsFormEndLabel => 'Target date (optional)';

  @override
  String get goalsNoEndDate => 'Open-ended';

  @override
  String get goalsFormStatusLabel => 'Status';

  @override
  String get goalsStatusPlanned => 'Planned';

  @override
  String get goalsStatusActive => 'Active';

  @override
  String get goalsStatusDone => 'Done';

  @override
  String get goalsStatusAborted => 'Aborted';

  @override
  String get goalsTargetTypeLabel => 'Target';

  @override
  String get goalsTargetTypeNone => 'None';

  @override
  String get goalsTargetTypeNumeric => 'Numeric';

  @override
  String get goalsTargetTypeBoolean => 'Achieve';

  @override
  String get goalsTargetValueLabel => 'Target value';

  @override
  String get goalsTargetValueInvalid => 'Enter a number';

  @override
  String get goalsUnitLabel => 'Unit';

  @override
  String get goalsBaselineLabel => 'Starting value';

  @override
  String get goalsReminderLabel => 'Daily goal reminder';

  @override
  String get goalsReminderSubtitle =>
      'A notification keeps this goal on your radar.';

  @override
  String get goalsReminderTimeLabel => 'Reminder time';

  @override
  String get goalsRelatedTasks => 'Related tasks';

  @override
  String get goalsNoLinkedTasks => 'No related tasks yet.';

  @override
  String get goalsDeleteConfirmTitle => 'Delete goal?';

  @override
  String get goalsDeleteConfirmBody =>
      'The goal and its progress log will be permanently deleted.';

  @override
  String get goalsMarkActive => 'Activate';

  @override
  String get goalsMarkDone => 'Mark done';

  @override
  String get goalsAbort => 'Abort';

  @override
  String get goalsReopen => 'Reopen';

  @override
  String get goalsProgressSection => 'Progress';

  @override
  String get goalsRecordProgress => 'Record progress';

  @override
  String get goalsCurrentValueLabel => 'Current';

  @override
  String get goalsTargetLabel => 'Target';

  @override
  String get goalsAchievedQuestion => 'Achieved? (1 = yes)';

  @override
  String get goalsAchieved => 'Achieved';

  @override
  String get goalsNotAchieved => 'Not yet';

  @override
  String get goalsProgressNoteHint => 'Note (optional)';

  @override
  String get goalsProgressDateLabel => 'Recorded on';

  @override
  String get goalsLogTitle => 'Log';

  @override
  String get goalsNoProgressYet => 'Nothing recorded yet.';

  @override
  String get goalsEmptyAllTitle => 'No goals yet';

  @override
  String get goalsEmptyAll =>
      'Set a long-term outcome to work toward and link it to your tags.';

  @override
  String get goalsEmptyFilterTitle => 'No goals here';

  @override
  String get goalsEmptyFilter => 'No goals carry the selected tags.';

  @override
  String get cascadeDeleteBody => 'This will be permanently deleted.';

  @override
  String cascadeDeleteBodyWithTasks(int count) {
    return 'Also delete $count linked task(s)? You can keep them or delete them together.';
  }

  @override
  String get cascadeDeleteOnly => 'Delete only';

  @override
  String get cascadeDeleteWithTasks => 'Delete with tasks';

  @override
  String get settingsCascadeDeleteLabel => 'Delete behavior';

  @override
  String get settingsCascadeDeleteHelp =>
      'When deleting a goal, choose whether to also delete its linked tasks.';

  @override
  String get settingsCascadeAsk => 'Ask each time';

  @override
  String get settingsCascadeAlways => 'Always delete tasks';

  @override
  String get settingsCascadeNever => 'Never delete tasks';

  @override
  String get templatesDuplicate => 'Duplicate';

  @override
  String get cascadeDeleteTitleWithTasks => 'Delete linked tasks?';

  @override
  String get cascadeDeleteKeepTasks => 'Keep tasks';

  @override
  String goalDeleted(String name) {
    return 'Goal \"$name\" deleted';
  }

  @override
  String get receiptsNonePending => 'Nothing waiting to be sent';

  @override
  String get receiptListSentNote =>
      'Sent receipts are removed from the phone and live on the server.';

  @override
  String get receiptSendAll => 'Send all';

  @override
  String get receiptSendSelected => 'Send selected';

  @override
  String receiptSelectedCount(int count) {
    return '$count selected';
  }

  @override
  String receiptSendingProgress(int done, int total) {
    return 'Sending $done of $total';
  }

  @override
  String receiptSentToServer(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count receipts sent to the server',
      one: 'Receipt sent to the server',
    );
    return '$_temp0';
  }

  @override
  String receiptSentCount(int count) {
    return '$count sent';
  }

  @override
  String receiptFailedCount(int count) {
    return '$count failed';
  }

  @override
  String receiptNoPictureCount(int count) {
    return '$count without a picture';
  }

  @override
  String receiptSaveFailedCount(int count) {
    return '$count could not be added';
  }

  @override
  String get receiptsNoServer =>
      'No sync server configured — receipts stay on this phone.';

  @override
  String get receiptOpenSync => 'Open sync settings';

  @override
  String get receiptStatusParsing => 'Reading…';

  @override
  String get syncHubTitle => 'Sync & Backup';

  @override
  String get syncGlobalPool => 'Global pool';

  @override
  String get syncGlobalPoolHint =>
      'Pull shared exercises, ingredients and currencies';

  @override
  String get syncPersonalPool => 'Personal pool';

  @override
  String get syncPersonalPoolHint =>
      'Push/pull your tasks, notes, goals, workouts, templates, meals, body, budget';

  @override
  String get syncLocalBackup => 'Local backup';

  @override
  String get syncLocalBackupHint => 'Export to file or restore from file';

  @override
  String syncErrorUnreachable(String url) {
    return 'Cannot reach the server at $url. Check that the sync server is running on the computer and that the phone is on the same Wi-Fi network (or configured via adb reverse). Use \"Test /health\" above to retry.';
  }

  @override
  String get syncErrorServerTooOld =>
      'This server is an older version that cannot receive this data yet. Update the sync server on the computer, then push again.';

  @override
  String get syncErrorUnknownOperation =>
      'The server does not recognise this sync operation — its version may be too old. Update the sync server on the computer, then try again.';

  @override
  String get syncErrorKeyRejected =>
      'The server rejected the API key. Check the key for this server (remove it, then re-add or re-scan the QR code).';

  @override
  String get syncErrorTooLarge =>
      'This data set is too large for the server to accept in one go. Push fewer categories at once (uncheck some boxes above).';

  @override
  String get syncErrorServerInternal =>
      'The server hit an internal problem while receiving this data. Its recent activity was logged on the computer — check the server console output.';

  @override
  String syncConnected(String url) {
    return '✓ Connected ($url)';
  }

  @override
  String syncConnectionFailed(String reason) {
    return 'Connection failed — $reason';
  }

  @override
  String get syncAddServer => 'Add server';

  @override
  String get syncServerUrl => 'Server URL';

  @override
  String get syncApiKey => 'API key';

  @override
  String get commonAdd => 'Add';

  @override
  String get syncInvalidUrl => 'Invalid URL';

  @override
  String get syncApiKeyRequired => 'API key required';

  @override
  String get syncServerExists => 'Server already exists';

  @override
  String get syncServers => 'Servers';

  @override
  String get syncServersHint =>
      'Add multiple server URL + API key pairs. Select active to sync. Keep adb reverse + http://127.0.0.1:3030 for hotspot.';

  @override
  String get syncNoServers => 'No servers yet — add one via Scan QR or Add';

  @override
  String get syncRemoveServerTitle => 'Remove server?';

  @override
  String syncRemoveServerBody(String label) {
    return 'Remove $label?';
  }

  @override
  String get syncScanQr => 'Scan QR';

  @override
  String get syncNoActiveServer => 'No active server';

  @override
  String get syncTestHealth => 'Test /health';

  @override
  String get syncNever => 'never';

  @override
  String syncMinutesAgo(int n) {
    return '${n}m ago';
  }

  @override
  String syncHoursAgo(int n) {
    return '${n}h ago';
  }

  @override
  String syncDaysAgo(int n) {
    return '${n}d ago';
  }

  @override
  String syncLastSync(String when) {
    return 'Last sync: $when';
  }

  @override
  String get commonLoading => 'Loading…';

  @override
  String get syncSelectExercises => 'Select exercises…';

  @override
  String get syncSelectIngredients => 'Select ingredients…';

  @override
  String get syncNoExercisesOnServer => 'No exercises on server';

  @override
  String get syncNoIngredientsOnServer => 'No ingredients on server';

  @override
  String get syncSelectServerExercises => 'Select server exercises';

  @override
  String get syncSearchServerExercises => 'Search server exercises';

  @override
  String get syncSelectServerIngredients => 'Select server ingredients';

  @override
  String get syncSearchServerIngredients => 'Search server ingredients';

  @override
  String get syncRefreshList => 'Refresh list';

  @override
  String syncCouldNotPush(String entity, String reason) {
    return 'Could not push $entity — $reason';
  }

  @override
  String syncCouldNotPull(String entity, String reason) {
    return 'Could not pull $entity — $reason';
  }

  @override
  String get syncUnknownError => 'unknown error';

  @override
  String syncPulledWithErrors(String entities) {
    return 'Pulled with errors: $entities';
  }

  @override
  String get syncRelatedExercises => 'Exercises (related)';

  @override
  String syncPushEntity(String entity) {
    return 'Push $entity';
  }

  @override
  String syncPullEntity(String entity) {
    return 'Pull $entity';
  }

  @override
  String get syncExerciseUpdates => 'Update exercises on this phone';

  @override
  String get syncPushAll => 'Push all';

  @override
  String get syncPullAll => 'Pull all';

  @override
  String get syncEntityTags => 'Tags';

  @override
  String get syncEntityExercises => 'Exercises';

  @override
  String get syncEntityTasks => 'Tasks';

  @override
  String get syncEntityNotes => 'Notes';

  @override
  String get syncEntityGoals => 'Goals';

  @override
  String get syncEntityWorkouts => 'Workouts';

  @override
  String get syncEntityTemplates => 'Templates';

  @override
  String get syncEntityStores => 'Stores';

  @override
  String get syncEntityIngredients => 'Ingredients';

  @override
  String get syncEntityFoods => 'Foods';

  @override
  String get syncEntityMeals => 'Meals';

  @override
  String get syncEntityBody => 'Body';

  @override
  String get syncEntityBudget => 'Budget';

  @override
  String get syncEntityTransactions => 'Transactions';

  @override
  String get syncEntityReceipts => 'Receipts';

  @override
  String get syncEntitySettings => 'Settings';

  @override
  String get syncEntityProfile => 'Profile';

  @override
  String get syncBackupFormatHint =>
      'JSON → .json.gz (compressed, filtered by selection)';

  @override
  String syncBackupGroupsSelected(int selected, int total) {
    return '$selected/$total groups — applies to both Export and Import';
  }

  @override
  String get syncExport => 'Export';

  @override
  String get syncImport => 'Import';

  @override
  String get syncSelectOneGroup => 'Select at least one group';

  @override
  String syncExportJson(int count) {
    return 'Export JSON ($count)';
  }

  @override
  String get syncImportJson => 'Import JSON';

  @override
  String get syncServerCopy => 'Server copy';

  @override
  String get syncServerCopyHint =>
      'Upload a compressed JSON backup, or restore the one stored on the computer';

  @override
  String get syncBackUpToServer => 'Back up to server';

  @override
  String get syncRestoreFromServer => 'Restore from server';

  @override
  String get syncReplaceLocalTitle => 'Replace local data?';

  @override
  String get syncReplaceFromServerBody =>
      'Importing will delete the existing rows in every backed-up group and restore the copy stored on the server.';

  @override
  String syncReplaceFromFileBody(String groups) {
    return 'Importing will delete the existing rows in these groups and restore the backup: $groups.';
  }

  @override
  String get syncEntityCurrencies => 'Currencies';

  @override
  String get syncNotConfiguredOpenHub =>
      'Sync server not configured — open Sync & Backup to set URL';

  @override
  String syncTimeoutWithSeconds(int seconds) {
    return 'Server not reachable — check URL/key or increase timeout in Settings → Advanced (${seconds}s)';
  }

  @override
  String get commonOpen => 'Open';

  @override
  String get syncNow => 'Sync now';

  @override
  String get syncNowHint => 'Sends your changes, then fetches the server’s';

  @override
  String syncStep(String entity) {
    return 'Syncing $entity…';
  }

  @override
  String get syncYourData => 'Your data';

  @override
  String syncShowAll(int count) {
    return 'Show all $count';
  }

  @override
  String get syncShowLess => 'Show less';

  @override
  String get syncLibraryTitle => 'Library on the server';

  @override
  String get syncLibraryHint =>
      'Nothing downloads on its own. Pick what you want on this phone.';

  @override
  String syncOnPhoneCount(int count) {
    return '$count on this phone';
  }

  @override
  String get syncBrowse => 'Browse';

  @override
  String get syncBackups => 'Backups';

  @override
  String get syncBackupsSubtitle => 'File export · server copy · restore';

  @override
  String get syncServerSheetTitle => 'Server';

  @override
  String syncStatusConnected(String server) {
    return '$server · connected';
  }

  @override
  String syncStatusOffline(String server) {
    return '$server · not reachable';
  }

  @override
  String syncStatusChecking(String server) {
    return '$server · checking…';
  }

  @override
  String get syncNoServerYet => 'No server yet';

  @override
  String get syncRescanQr => 'Rescan QR code';

  @override
  String get syncRescanQrHint =>
      'Use when the computer’s address or key changed. Replaces this server’s URL and key.';

  @override
  String get syncRescanQrTooltip => 'Rescan server QR code';

  @override
  String get syncTestConnection => 'Test connection';

  @override
  String get syncAddServerByHand => 'Add a server by hand';

  @override
  String get syncServerUpdated => 'Server updated';

  @override
  String get syncSendToServer => 'Send to server';

  @override
  String get syncGetFromServer => 'Get from server';

  @override
  String get syncRescan => 'Rescan';

  @override
  String syncCantReach(String server) {
    return 'Can’t reach $server';
  }

  @override
  String get syncCantReachHint =>
      'Your data stays on this phone. Rescan if the computer’s address changed.';

  @override
  String get syncBackup => 'Backup';

  @override
  String get commonError => 'Error';

  @override
  String get dashboardStableTrend => 'Stable trend';

  @override
  String get dashboardTrendingDown => '→ trending down';

  @override
  String get dashboardTrendingUp => '→ trending up';

  @override
  String dashboardDelta7d(String delta) {
    return '$delta (7d)';
  }

  @override
  String dashboardDelta30d(String delta) {
    return '$delta (30d)';
  }

  @override
  String get dashboardToday => 'Today';

  @override
  String get budgetRecent => 'Recent';

  @override
  String get settingsSync => 'Sync';

  @override
  String get settingsSyncSubtitle => 'Servers & backup — open Sync & Backup';

  @override
  String get selectSheetTitle => 'Select';

  @override
  String selectSheetCount(int count) {
    return '$count items';
  }

  @override
  String get selectSheetSelectAll => 'Select all';

  @override
  String selectSheetSyncSelected(int count) {
    return 'Sync selected ($count)';
  }

  @override
  String get wizardSkip => 'Skip';

  @override
  String get wizardDone => 'Done';

  @override
  String get ingredientOffApply => 'Apply to form';

  @override
  String get ingredientOffImport => 'Save to server & apply';

  @override
  String get ingredientOffShare => 'Share OpenFoodFacts link';

  @override
  String get workoutStartedNoNotification =>
      'Workout started, but the notification could not be shown. Allow notifications and set battery to Unrestricted.';

  @override
  String syncQrInvalid(String payload) {
    return 'Invalid QR — expected $payload';
  }

  @override
  String syncQrHint(String payload) {
    return 'Point camera at QR with $payload';
  }

  @override
  String get dashboardNutrition => 'Nutrition';

  @override
  String get dashboardTasks => 'Tasks';

  @override
  String get dashboardTraining => 'Training';

  @override
  String get dashboardWeight => 'Weight';

  @override
  String get dashboardMoney => 'Money';

  @override
  String dashboardKcalLeft(int count) {
    return '$count left';
  }

  @override
  String dashboardKcalOver(int count) {
    return '$count over';
  }

  @override
  String get dashboardNoMealsToday => 'Nothing logged yet today.';

  @override
  String get dashboardLogMeal => 'Log meal';

  @override
  String dashboardTasksDone(int done, int total) {
    return '$done of $total done';
  }

  @override
  String dashboardTasksMore(int count) {
    return '+$count more';
  }

  @override
  String get dashboardNoTasksToday => 'Nothing planned for today.';

  @override
  String get dashboardThisWeek => 'This week';

  @override
  String dashboardStartedAt(String time) {
    return 'Started $time';
  }

  @override
  String get dashboardContinue => 'Continue';

  @override
  String dashboardGoalsActive(int count) {
    return '$count active';
  }

  @override
  String get dashboardGoalsEmptyHint =>
      'No goals yet. Track a lift, a saving target or a distance.';

  @override
  String get dashboardSetGoal => 'Set a goal';

  @override
  String get dashboardNoAccounts =>
      'No accounts yet. They arrive from the server when you sync.';

  @override
  String get dashboardSpent => 'spent';

  @override
  String dashboardIncome(String amount) {
    return 'Income $amount';
  }

  @override
  String syncSending(String entity) {
    return 'Sending $entity…';
  }

  @override
  String syncFetching(String entity) {
    return 'Fetching $entity…';
  }

  @override
  String get syncOpen => 'Open Sync';

  @override
  String get settingsDashboard => 'Dashboard';

  @override
  String get settingsDashboardSubtitle => 'Cards and their order';

  @override
  String get settingsDashboardHint =>
      'Drag to reorder. Switched-off cards are hidden.';

  @override
  String get settingsResetOrder => 'Reset to default';

  @override
  String get settingsSearch => 'Search settings';

  @override
  String settingsNoResults(String query) {
    return 'No settings match “$query”';
  }

  @override
  String get settingsMore => 'More';

  @override
  String get settingsPalettes => 'Palettes';

  @override
  String get settingsGeneral => 'General';

  @override
  String get trainingTitle => 'Training';

  @override
  String get trainingRecent => 'Recent';

  @override
  String get trainingAll => 'All';

  @override
  String get trainingStart => 'Start';

  @override
  String get trainingStartAgain => 'Start again';

  @override
  String get trainingNew => 'New';

  @override
  String get trainingNewWorkout => 'New workout';

  @override
  String get trainingNoWorkouts =>
      'Your workouts will show here once you finish one. Start one with +.';

  @override
  String get trainingNoTemplates =>
      'Save any workout as a template from its ⋮ menu.';

  @override
  String trainingLastDone(String day, int count) {
    return 'last $day · ×$count';
  }

  @override
  String trainingLast(String day) {
    return 'last $day';
  }

  @override
  String get trainingNeverDone => 'not done yet';

  @override
  String trainingTemplateSize(int exercises, int sets) {
    return '$exercises ex · $sets sets';
  }

  @override
  String trainingRunningFor(int minutes) {
    return '$minutes min so far';
  }

  @override
  String get trainingWorkouts => 'Workouts';

  @override
  String get trainingSearchWorkouts => 'Search workouts';

  @override
  String get trainingAllTime => 'All';

  @override
  String get trainingRange => 'Range';

  @override
  String trainingLastDays(int count) {
    return 'Last $count days';
  }

  @override
  String trainingLastMonths(int count) {
    return 'Last $count months';
  }

  @override
  String get trainingThisYear => 'This year';

  @override
  String get trainingPickDates => 'Pick dates';

  @override
  String get trainingNoMatchTitle => 'No workouts here';

  @override
  String get trainingNoMatchBody => 'Try another month or range.';

  @override
  String get trainingCascadeExercises => 'Exercises';

  @override
  String get trainingCascadeSets => 'Planned sets';

  @override
  String get trainingSearchTemplates => 'Search templates';

  @override
  String workoutDetailPrLine(int count, String detail) {
    return '$count PR · $detail';
  }

  @override
  String workoutDetailVsLast(String change) {
    return '$change vs last time';
  }

  @override
  String get workoutDetailTime => 'Time';

  @override
  String get workoutDetailSets => 'Sets';

  @override
  String get workoutDetailAvgRest => 'Avg rest';

  @override
  String get workoutDetailBurned => 'Burned';

  @override
  String get workoutDetailSaveTemplate => 'Save as template';

  @override
  String get workoutDetailOther => 'Other';

  @override
  String get workoutDetailDelete => 'Delete workout';

  @override
  String workoutDetailDeleteConsequence(int count) {
    return 'Also removes $count logged sets';
  }

  @override
  String workoutDetailFromTemplate(String name) {
    return 'From template $name';
  }

  @override
  String workoutDetailSetsDone(int count) {
    return '$count sets';
  }

  @override
  String workoutDetailAvgRestShort(String rest) {
    return 'avg rest $rest';
  }

  @override
  String get workoutDetailNotDone => 'Not done';

  @override
  String get trainingCascadeSetsDone => 'Logged sets';

  @override
  String exerciseFilterShow(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: 'Show $count exercises',
      one: 'Show 1 exercise',
    );
    return '$_temp0';
  }

  @override
  String get exerciseDetailChartWeight => 'Weight';

  @override
  String get exerciseDetailChartReps => 'Reps';

  @override
  String get exerciseDetailChartVolume => 'Volume';

  @override
  String get exerciseDetailChartDuration => 'Duration';

  @override
  String get exerciseDetailSessions => 'Sessions';

  @override
  String get exerciseDetailBest => 'Best';

  @override
  String get exerciseDetailLast => 'Last';

  @override
  String get exerciseDetailSessionCount => 'Sessions';

  @override
  String exerciseDetailSince(String date) {
    return 'since $date';
  }

  @override
  String get exerciseDetailMuscles => 'Muscles';

  @override
  String get exerciseDetailDelete => 'Delete exercise';

  @override
  String get macroProtein => 'Protein';

  @override
  String get macroCarbs => 'Carbs';

  @override
  String get macroFat => 'Fat';

  @override
  String get macroFiber => 'Fiber';

  @override
  String get macroSodium => 'Sodium';

  @override
  String get macroSugar => 'Sugar';

  @override
  String foodHistoryFoods(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count foods',
      one: '1 food',
    );
    return '$_temp0';
  }

  @override
  String get foodHistoryEditMeal => 'Edit meal';

  @override
  String get foodHistoryLogAgain => 'Log again now';

  @override
  String foodHistoryLoggedAgain(int kcal) {
    return 'Logged again · $kcal kcal';
  }

  @override
  String get foodHistorySearch => 'Search foods';

  @override
  String get foodHistoryNoMatchTitle => 'No meals here';

  @override
  String get foodHistoryNoMatchBody => 'Try another month, range or search.';

  @override
  String mealEditBarcodeUnknown(String code) {
    return 'No ingredient has barcode $code';
  }

  @override
  String get mealEditItemName => 'Meal';

  @override
  String get mealEditDelete => 'Delete meal';

  @override
  String mealEditDay(String eaten) {
    return 'day $eaten kcal';
  }

  @override
  String mealEditDayOf(String eaten, String target) {
    return 'day $eaten / $target';
  }

  @override
  String get mealEditSearch => 'Add food';

  @override
  String get mealEditScan => 'Scan barcode';

  @override
  String get mealEditNoMatch => 'No food matches';

  @override
  String get mealEditRecent => 'Recent';

  @override
  String get mealEditRecipe => 'Recipe';

  @override
  String mealEditLast(String grams) {
    return 'last $grams g';
  }

  @override
  String mealEditPer100(int kcal) {
    return '$kcal kcal/100 g';
  }

  @override
  String get recipeSearch => 'Search recipes';

  @override
  String get recipeSortNewest => 'Newest';

  @override
  String get recipeSortName => 'Name';

  @override
  String get recipeSortKcal => 'kcal';

  @override
  String recipeCooked(String grams) {
    return '$grams g cooked';
  }

  @override
  String recipeEaten(String grams) {
    return '$grams g eaten';
  }

  @override
  String recipeLeft(String grams) {
    return '$grams g left';
  }

  @override
  String recipeNoneEaten(String grams) {
    return '$grams g · none eaten yet';
  }

  @override
  String get recipeAllEaten => 'All eaten';

  @override
  String get recipeFinished => 'Finished';

  @override
  String get recipeMarkFinished => 'Mark as finished';

  @override
  String get recipeMarkUnfinished => 'Not finished';

  @override
  String recipeMarkedFinished(String name) {
    return '\"$name\" marked as finished';
  }

  @override
  String recipeMarkedUnfinished(String name) {
    return '\"$name\" is no longer finished';
  }

  @override
  String get recipeFilterActive => 'Active';

  @override
  String get recipeFilterAll => 'All';

  @override
  String get recipeEdit => 'Edit recipe';

  @override
  String get recipeMissingIngredient => 'Missing ingredient';

  @override
  String get recipeColIngredient => 'Ingredient';

  @override
  String get recipeTypeIngredient => 'Type an ingredient…';

  @override
  String get recipeRaw => 'Raw';

  @override
  String get recipePer100 => '/100 g';

  @override
  String recipeYield(int percent) {
    return 'yield $percent%';
  }

  @override
  String get recipeDelete => 'Delete recipe';

  @override
  String get recipeDeleteConsequence => 'Meals already logged keep it';

  @override
  String get recipeCookedWeight => 'Cooked weight';

  @override
  String ingredientSearchCount(int count) {
    return 'Search $count ingredients';
  }

  @override
  String get ingredientTabNutrition => 'Nutrition';

  @override
  String get ingredientPer100 => 'per 100 g';

  @override
  String get ingredientCalories => 'Calories';

  @override
  String get ingredientOfWhichSugar => 'of which sugar';

  @override
  String get ingredientDelete => 'Delete ingredient';

  @override
  String get ingredientDeleteConsequence => 'Recipes and past meals keep it';

  @override
  String moneyTransferTo(String account) {
    return 'Transfer to $account';
  }

  @override
  String moneyTransferFrom(String account) {
    return 'Transfer from $account';
  }

  @override
  String moneyOriginalAt(
    String amount,
    String rate,
    String base,
    String currency,
  ) {
    return '$amount at 1 $currency = $rate $base';
  }

  @override
  String get moneyFieldAccounts => 'Accounts';

  @override
  String get moneyFieldAccount => 'Account';

  @override
  String get moneyFieldCategory => 'Category';

  @override
  String get moneyFieldDate => 'Date';

  @override
  String get moneyFieldNote => 'Note';

  @override
  String moneyOpenStatement(String account) {
    return 'Open $account';
  }

  @override
  String moneyThisMonth(String amount) {
    return '$amount this month';
  }

  @override
  String get moneyGroupEveryday => 'Everyday';

  @override
  String get moneyGroupSavings => 'Savings & investment';

  @override
  String get moneyGroupOther => 'Other';

  @override
  String get moneyRecent => 'Recent';

  @override
  String get moneySearch => 'Search notes and categories';

  @override
  String get moneyNoMatchTitle => 'No transactions here';

  @override
  String get moneyNoMatchBody => 'Try other filters.';

  @override
  String get moneyKindIn => 'In';

  @override
  String get moneyKindOut => 'Out';

  @override
  String get moneyKindTransfers => 'Transfers';

  @override
  String get moneyFilters => 'Filters';

  @override
  String moneyFiltersCount(int count) {
    return 'Filters · $count';
  }

  @override
  String get moneyClearFilters => 'Clear';

  @override
  String get moneyWhen => 'When';

  @override
  String get moneyType => 'Type';

  @override
  String moneyShowCount(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: 'Show $count transactions',
      one: 'Show 1 transaction',
      zero: 'No transactions',
    );
    return '$_temp0';
  }

  @override
  String moneyIn(String amount) {
    return 'In $amount';
  }

  @override
  String moneyOut(String amount) {
    return 'Out $amount';
  }

  @override
  String get plannerViewsTooltip => 'Day, week or month';

  @override
  String get plannerTabTasks => 'Tasks';

  @override
  String get plannerTabGoals => 'Goals';

  @override
  String plannerDoneOf(int done, int total) {
    return '$done of $total done';
  }

  @override
  String get quickAddEndTime => 'End time (optional)';

  @override
  String get quickAddRepeatNone => 'Doesn\'t repeat';

  @override
  String get quickAddRepeatDaily => 'Every day';

  @override
  String get quickAddRepeatWeekly => 'Every week';

  @override
  String get quickAddRepeatMonthly => 'Every month';

  @override
  String get quickAddRepeat => 'Repeat';

  @override
  String get quickAddNoGoal => 'No goal';

  @override
  String get quickAddGoal => 'Goal';

  @override
  String get quickAddTime => 'Time';

  @override
  String get quickAddHint => 'New task';

  @override
  String quickAddAnother(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count added · next task',
      one: 'Added · next task',
    );
    return '$_temp0';
  }

  @override
  String get quickAddMore => 'More options';

  @override
  String get quickAddAdd => 'Add';

  @override
  String get goalSourceManual => 'Manual';

  @override
  String goalLast(String when) {
    return 'last $when';
  }

  @override
  String goalUpdated(String when) {
    return 'updated $when';
  }

  @override
  String get goalToday => 'today';

  @override
  String get goalYesterday => 'yesterday';

  @override
  String goalSourceExerciseBest(String exercise) {
    return 'Auto · best $exercise set';
  }

  @override
  String goalSourceExerciseDistance(String exercise) {
    return 'Auto · longest $exercise';
  }

  @override
  String get goalSourceWorkouts => 'Auto · workouts done';

  @override
  String get goalSourceBodyWeight => 'Auto · body weight';

  @override
  String goalSourceAccount(String account) {
    return 'Auto · $account balance';
  }

  @override
  String get goalSourceProtein => 'Auto · protein, 7-day average';

  @override
  String get goalSourceTasks => 'Auto · linked tasks done';

  @override
  String goalBy(String date) {
    return 'by $date';
  }

  @override
  String goalTasksDone(int done, int total) {
    return '$done of $total tasks done';
  }

  @override
  String goalNext(String task) {
    return 'next: $task';
  }

  @override
  String goalOf(String target) {
    return 'of $target';
  }

  @override
  String get goalRecord => 'Record';

  @override
  String goalTabTasks(int count) {
    return 'Tasks · $count';
  }

  @override
  String get goalTrackTitle => 'Track progress from';

  @override
  String get goalTrackLabel => 'Track progress';

  @override
  String get goalTrackManualHint => 'You record each value';

  @override
  String get goalTrackPickExercise => 'Which exercise?';

  @override
  String get goalTrackExerciseBest => 'Best set';

  @override
  String get goalTrackExerciseBestHint =>
      'Heaviest weight lifted in an exercise';

  @override
  String get goalTrackExerciseDistance => 'Longest distance';

  @override
  String get goalTrackExerciseDistanceHint =>
      'Longest run, ride or swim of an exercise';

  @override
  String get goalTrackWorkouts => 'Workouts done';

  @override
  String get goalTrackWorkoutsHint =>
      'Finished workouts since the goal started';

  @override
  String get goalTrackBodyWeight => 'Body weight';

  @override
  String get goalTrackBodyWeightHint => 'Your latest weigh-in';

  @override
  String get goalTrackAccount => 'Account balance';

  @override
  String get goalTrackAccountHint => 'Balance of one of your accounts';

  @override
  String get goalTrackProtein => 'Protein';

  @override
  String get goalTrackProteinHint => 'Average daily protein over 7 days';

  @override
  String get goalTrackTasks => 'Linked tasks';

  @override
  String get goalTrackTasksHint => 'How many linked tasks are done';

  @override
  String get goalReminderReplyBody =>
      'How much so far? Reply with the new value.';

  @override
  String get goalReminderReplyAction => 'Record';

  @override
  String get goalReminderReplyHint => 'New value';

  @override
  String get dashboardKcalLeftShort => 'kcal left';

  @override
  String get dashboardKcalOverShort => 'kcal over';

  @override
  String dashboardPlannedOn(String date) {
    return 'Planned · $date';
  }

  @override
  String dashboardNowUntil(String time) {
    return 'Now · until $time';
  }

  @override
  String dashboardNextAt(String time) {
    return 'Next · $time';
  }

  @override
  String get dashboardNextUp => 'Next';

  @override
  String get dashboardAllDoneToday => 'All done for today';

  @override
  String dashboardGoalBehind(String amount) {
    return 'Behind pace: needs $amount a week';
  }

  @override
  String get dashboardGoalOnPace => 'On pace';

  @override
  String dashboardGoalBy(String date) {
    return 'by $date';
  }

  @override
  String dashboardOfIncome(String amount) {
    return 'of $amount in';
  }

  @override
  String dashboardAmountLeft(String amount) {
    return '$amount left';
  }

  @override
  String dashboardAmountOver(String amount) {
    return '$amount over';
  }

  @override
  String dashboardDaysLeftInMonth(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count days left',
      one: '1 day left',
    );
    return '$_temp0';
  }

  @override
  String get settingsPaletteCustom => 'Custom';

  @override
  String get settingsPaletteEditCustom => 'Edit custom palette';

  @override
  String get customPaletteTitleDark => 'Custom dark palette';

  @override
  String get customPaletteTitleLight => 'Custom light palette';

  @override
  String get customPaletteHint =>
      'Base16 colors. Each one says what it colors; type a hex value to change it.';

  @override
  String get customPaletteInUse => 'In use';

  @override
  String get customPaletteUse => 'Use this palette';

  @override
  String get customPalettePaste => 'Paste base16 colors';

  @override
  String get customPaletteReset => 'Reset to defaults';

  @override
  String customPalettePasted(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count colors pasted',
      one: '1 color pasted',
    );
    return '$_temp0';
  }

  @override
  String get customPalettePasteNone => 'No base16 colors in the clipboard';

  @override
  String get paletteRoleBackground => 'background';

  @override
  String get paletteRoleCards => 'cards';

  @override
  String get paletteRoleChips => 'chips and tracks';

  @override
  String get paletteRoleSheets => 'sheets and menus';

  @override
  String get paletteRoleText => 'text';

  @override
  String get paletteRoleSecondaryText => 'secondary text';

  @override
  String get paletteRoleLines => 'lines';

  @override
  String get paletteRoleAccent => 'accent';

  @override
  String get paletteRoleTextOnColor => 'text on colored buttons';

  @override
  String get paletteRoleSuccess => 'success';

  @override
  String get paletteRoleWarning => 'warning';

  @override
  String get paletteRoleDanger => 'danger';

  @override
  String get paletteRoleUnused => 'Not used yet';
}
