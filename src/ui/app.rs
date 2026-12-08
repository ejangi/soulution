use std::path::PathBuf;
use std::time::Duration;

use chrono::Utc;
use gpui::{
    AnyElement, App, Context, CursorStyle, Decorations, Div, Entity, EntityId, FocusHandle,
    Focusable, FontWeight, MouseButton, ObjectFit, PathPromptOptions, Render, ResizeEdge,
    ScrollHandle, Subscription, Window, WindowControlArea, actions, div, img, point, prelude::*,
    px, rgba,
};

use crate::export::{export_markdown, export_pdf};
use crate::model::{Problem, Solution, WizardStep, time_ago};
use crate::storage::config::{default_storage_dir, expand_tilde};
use crate::storage::repository::build_filename;
use crate::storage::{AppConfig, LoadWarning, ProblemEntry, ProblemRepository};
use crate::ui::EmbeddedAssets;
use crate::ui::text_input::{TextInput, TextInputEvent};
use crate::ui::theme::Theme;

actions!(
    soulution_app,
    [
        QuitApp,
        CloseWindowAction,
        NewProblemAction,
        SaveAction,
        TabNextAction,
        TabPrevAction,
        DismissDialogAction,
    ]
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ViewMode {
    Welcome,
    Wizard,
    Settings,
}

struct ListInputRow {
    input: Entity<TextInput>,
    _sub: Subscription,
}

struct EvalSolutionInputs {
    pro_rows: Vec<ListInputRow>,
    con_rows: Vec<ListInputRow>,
}

pub struct SoulutionApp {
    focus_handle: FocusHandle,
    config: AppConfig,
    cli_dir_override: Option<PathBuf>,
    repo: ProblemRepository,
    entries: Vec<ProblemEntry>,
    warnings: Vec<LoadWarning>,

    view_mode: ViewMode,
    active_problem: Problem,
    active_path: Option<PathBuf>,
    current_step: WizardStep,
    dirty: bool,
    show_problem_options: bool,
    wizard_scroll_handle: ScrollHandle,
    sidebar_scroll_handle: ScrollHandle,
    settings_scroll_handle: ScrollHandle,
    options_scroll_handle: ScrollHandle,
    confirm_delete: bool,
    status_message: Option<String>,
    status_generation: u64,
    error_message: Option<String>,

    title_input: Entity<TextInput>,
    _title_sub: Option<Subscription>,
    solution_rows: Vec<ListInputRow>,
    eval_inputs: Vec<EvalSolutionInputs>,
    plan_rows: Vec<ListInputRow>,
    settings_dir_input: Entity<TextInput>,

    _settings_subscription: Option<Subscription>,
    _appearance_subscription: Option<Subscription>,
}

impl Focusable for SoulutionApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl SoulutionApp {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        cli_dir_override: Option<PathBuf>,
    ) -> Self {
        let config = AppConfig::load();
        let active_dir = cli_dir_override
            .clone()
            .unwrap_or_else(|| config.storage_dir.clone());
        let repo = ProblemRepository::new(active_dir.clone());

        let title_input = cx.new(|cx| {
            TextInput::new(cx, "", "What problem are you trying to solve?").with_large(true)
        });
        let settings_dir_input = cx.new(|cx| {
            TextInput::new(
                cx,
                active_dir.to_string_lossy().to_string(),
                "~/Documents/Soulution",
            )
        });

        let settings_sub = cx.subscribe(
            &settings_dir_input,
            |this, _, event: &TextInputEvent, cx| {
                if let TextInputEvent::Submitted(path_str) = event {
                    this.apply_storage_dir_string(path_str, cx);
                }
            },
        );

        let weak_self = cx.entity().downgrade();
        let appearance_sub = window.observe_window_appearance(move |_window, app| {
            if let Some(entity) = weak_self.upgrade() {
                entity.update(app, |_, cx| cx.notify());
            }
        });

        let mut app = Self {
            focus_handle: cx.focus_handle(),
            config,
            cli_dir_override,
            repo,
            entries: Vec::new(),
            warnings: Vec::new(),
            view_mode: ViewMode::Welcome,
            active_problem: Problem::new(),
            active_path: None,
            current_step: WizardStep::Define,
            dirty: false,
            show_problem_options: false,
            wizard_scroll_handle: ScrollHandle::new(),
            sidebar_scroll_handle: ScrollHandle::new(),
            settings_scroll_handle: ScrollHandle::new(),
            options_scroll_handle: ScrollHandle::new(),
            confirm_delete: false,
            status_message: None,
            status_generation: 0,
            error_message: None,
            title_input,
            _title_sub: None,
            solution_rows: Vec::new(),
            eval_inputs: Vec::new(),
            plan_rows: Vec::new(),
            settings_dir_input,
            _settings_subscription: Some(settings_sub),
            _appearance_subscription: Some(appearance_sub),
        };

        app.reload_problems(cx);
        app.rebuild_problem_inputs(window, cx);
        app
    }

    fn reload_problems(&mut self, cx: &mut Context<Self>) {
        match self.repo.load_all() {
            Ok(report) => {
                self.entries = report.entries;
                self.warnings = report.warnings;
                self.error_message = None;
            }
            Err(err) => {
                self.error_message = Some(format!("Could not read folder: {err}"));
            }
        }
        cx.notify();
    }

    fn start_new_problem(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_if_needed(cx);
        self.active_problem = Problem::new();
        self.active_path = None;
        self.current_step = WizardStep::Define;
        self.dirty = false;
        self.show_problem_options = false;
        self.confirm_delete = false;
        self.status_message = None;
        self.error_message = None;
        self.view_mode = ViewMode::Wizard;
        self.wizard_scroll_handle.set_offset(point(px(0.), px(0.)));
        self.rebuild_problem_inputs(window, cx);
        let focus = self.title_input.focus_handle(cx);
        window.focus(&focus);
        cx.notify();
    }

    fn open_problem(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.save_if_needed(cx);
        let Some(entry) = self.entries.get(index).cloned() else {
            return;
        };
        let step = entry.problem.resume_step();
        self.active_problem = entry.problem;
        self.active_path = Some(entry.path);
        self.current_step = step;
        self.dirty = false;
        self.show_problem_options = false;
        self.confirm_delete = false;
        self.status_message = None;
        self.error_message = None;
        self.view_mode = ViewMode::Wizard;
        self.wizard_scroll_handle.set_offset(point(px(0.), px(0.)));
        self.rebuild_problem_inputs(window, cx);
        self.focus_step_input(window, cx);
        cx.notify();
    }

    fn focus_step_input(&self, window: &mut Window, cx: &App) {
        match self.current_step {
            WizardStep::Define => {
                window.focus(&self.title_input.focus_handle(cx));
            }
            WizardStep::List => {
                if let Some(last) = self.solution_rows.last() {
                    window.focus(&last.input.focus_handle(cx));
                }
            }
            WizardStep::Evaluate => {
                if let Some(first_eval) = self.eval_inputs.first()
                    && let Some(first_pro) = first_eval.pro_rows.first()
                {
                    window.focus(&first_pro.input.focus_handle(cx));
                }
            }
            WizardStep::Plan => {
                if let Some(last) = self.plan_rows.last() {
                    window.focus(&last.input.focus_handle(cx));
                }
            }
            _ => {}
        }
    }

    /// Collect all currently visible text inputs in exact top-to-bottom visual order
    /// so Tab / Shift+Tab always reflects newly spawned or removed rows dynamically.
    fn visible_text_inputs(&self) -> Vec<Entity<TextInput>> {
        if self.show_problem_options {
            return Vec::new();
        }
        match self.view_mode {
            ViewMode::Welcome => Vec::new(),
            ViewMode::Settings => vec![self.settings_dir_input.clone()],
            ViewMode::Wizard => match self.current_step {
                WizardStep::Define => vec![self.title_input.clone()],
                WizardStep::List => self.solution_rows.iter().map(|r| r.input.clone()).collect(),
                WizardStep::Evaluate => {
                    let mut inputs = Vec::new();
                    for eval in &self.eval_inputs {
                        for row in &eval.pro_rows {
                            inputs.push(row.input.clone());
                        }
                        for row in &eval.con_rows {
                            inputs.push(row.input.clone());
                        }
                    }
                    inputs
                }
                WizardStep::Plan => self.plan_rows.iter().map(|r| r.input.clone()).collect(),
                WizardStep::Choose | WizardStep::Review => Vec::new(),
            },
        }
    }

    fn scroll_wizard_bounds_into_view(&self, input: &Entity<TextInput>, cx: &App) -> bool {
        if self.view_mode != ViewMode::Wizard {
            return false;
        }
        let Some(target) = input.read(cx).cursor_bounds() else {
            return false;
        };
        let viewport = self.wizard_scroll_handle.bounds();
        let max_scroll = self.wizard_scroll_handle.max_offset().height;
        if viewport.size.height <= px(1.) || max_scroll <= px(0.) {
            return false;
        }

        let padding = px(44.);
        let current = self.wizard_scroll_handle.offset();

        if target.bottom() + padding > viewport.bottom() {
            let delta = (target.bottom() + padding) - viewport.bottom();
            let new_y = (current.y - delta).max(-max_scroll).min(px(0.));
            if (new_y - current.y).abs() > px(0.5) {
                self.wizard_scroll_handle.set_offset(point(current.x, new_y));
                return true;
            }
        } else if target.top() - padding < viewport.top() {
            let delta = viewport.top() - (target.top() - padding);
            let new_y = (current.y + delta).max(-max_scroll).min(px(0.));
            if (new_y - current.y).abs() > px(0.5) {
                self.wizard_scroll_handle.set_offset(point(current.x, new_y));
                return true;
            }
        }
        false
    }

    fn scroll_wizard_input_into_view(
        &self,
        input: &Entity<TextInput>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.scroll_wizard_bounds_into_view(input, cx) {
            cx.notify();
        }
        // Also re-check after the next paint in case the input was newly spawned or grew vertically.
        let target = input.clone();
        let weak_self = cx.entity().downgrade();
        window.on_next_frame(move |_window, app| {
            if let Some(entity) = weak_self.upgrade() {
                entity.update(app, |this, cx| {
                    if this.scroll_wizard_bounds_into_view(&target, cx) {
                        cx.notify();
                    }
                });
            }
        });
    }

    fn focus_adjacent_input(
        &self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let inputs = self.visible_text_inputs();
        if inputs.is_empty() {
            return;
        }
        let current = inputs
            .iter()
            .position(|input| input.focus_handle(cx).is_focused(window));
        let next_idx = if forward {
            current.map(|i| (i + 1) % inputs.len()).unwrap_or(0)
        } else {
            current
                .map(|i| (i + inputs.len() - 1) % inputs.len())
                .unwrap_or(inputs.len() - 1)
        };
        let target = &inputs[next_idx];
        window.focus(&target.focus_handle(cx));
        self.scroll_wizard_input_into_view(target, window, cx);
    }

    fn make_solution_row(
        &self,
        initial: String,
        is_trailing: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> ListInputRow {
        let placeholder = if is_trailing {
            "Type a possible solution..."
        } else {
            "Possible solution"
        };
        let input = cx.new(|cx| TextInput::new(cx, initial, placeholder));
        let sub = cx.subscribe_in(
            &input,
            window,
            |this, entity, event: &TextInputEvent, window, cx| {
                this.on_solution_input_event(entity.entity_id(), event, window, cx);
            },
        );
        ListInputRow { input, _sub: sub }
    }

    fn make_pro_row(
        &self,
        initial: String,
        is_trailing: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> ListInputRow {
        let placeholder = if is_trailing { "Type a pro..." } else { "Pro" };
        let input = cx.new(|cx| TextInput::new(cx, initial, placeholder));
        let sub = cx.subscribe_in(
            &input,
            window,
            |this, entity, event: &TextInputEvent, window, cx| {
                this.on_pro_input_event(entity.entity_id(), event, window, cx);
            },
        );
        ListInputRow { input, _sub: sub }
    }

    fn make_con_row(
        &self,
        initial: String,
        is_trailing: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> ListInputRow {
        let placeholder = if is_trailing { "Type a con..." } else { "Con" };
        let input = cx.new(|cx| TextInput::new(cx, initial, placeholder));
        let sub = cx.subscribe_in(
            &input,
            window,
            |this, entity, event: &TextInputEvent, window, cx| {
                this.on_con_input_event(entity.entity_id(), event, window, cx);
            },
        );
        ListInputRow { input, _sub: sub }
    }

    fn make_plan_row(
        &self,
        initial: String,
        is_trailing: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> ListInputRow {
        let placeholder = if is_trailing {
            "Type the next step..."
        } else {
            "Plan step"
        };
        let input = cx.new(|cx| TextInput::new(cx, initial, placeholder));
        let sub = cx.subscribe_in(
            &input,
            window,
            |this, entity, event: &TextInputEvent, window, cx| {
                this.on_plan_input_event(entity.entity_id(), event, window, cx);
            },
        );
        ListInputRow { input, _sub: sub }
    }

    fn make_eval_inputs_for_solution(
        &self,
        solution: &Solution,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> EvalSolutionInputs {
        let mut pro_rows: Vec<ListInputRow> = solution
            .pros
            .iter()
            .map(|p| self.make_pro_row(p.clone(), false, window, cx))
            .collect();
        pro_rows.push(self.make_pro_row(String::new(), true, window, cx));

        let mut con_rows: Vec<ListInputRow> = solution
            .cons
            .iter()
            .map(|c| self.make_con_row(c.clone(), false, window, cx))
            .collect();
        con_rows.push(self.make_con_row(String::new(), true, window, cx));

        EvalSolutionInputs { pro_rows, con_rows }
    }

    fn rebuild_problem_inputs(&mut self, window: &Window, cx: &mut Context<Self>) {
        // Step 1: Title
        self.title_input = cx.new(|cx| {
            TextInput::new(
                cx,
                self.active_problem.title.clone(),
                "What problem are you trying to solve?",
            )
            .with_large(true)
        });
        let title_sub = cx.subscribe_in(
            &self.title_input,
            window,
            |this, _, event: &TextInputEvent, window, cx| match event {
                TextInputEvent::Changed(val) => {
                    this.active_problem.title = val.clone();
                    this.dirty = true;
                    this.status_message = None;
                    let input = this.title_input.clone();
                    this.scroll_wizard_input_into_view(&input, window, cx);
                    cx.notify();
                }
                TextInputEvent::Submitted(_) => {
                    this.go_to_step(WizardStep::List, window, cx);
                }
                TextInputEvent::BackspaceEmpty => {}
            },
        );
        self._title_sub = Some(title_sub);

        // Step 2: Solutions list + trailing empty input
        self.solution_rows.clear();
        for solution in &self.active_problem.solutions {
            let row = self.make_solution_row(solution.title.clone(), false, window, cx);
            self.solution_rows.push(row);
        }
        let trailing_sol = self.make_solution_row(String::new(), true, window, cx);
        self.solution_rows.push(trailing_sol);

        // Step 3: Evaluate pros & cons per solution (each with trailing empty input)
        self.eval_inputs.clear();
        for solution in &self.active_problem.solutions {
            let eval = self.make_eval_inputs_for_solution(solution, window, cx);
            self.eval_inputs.push(eval);
        }

        // Step 5: Plan items + trailing empty input
        self.plan_rows.clear();
        for item in &self.active_problem.plan {
            let row = self.make_plan_row(item.clone(), false, window, cx);
            self.plan_rows.push(row);
        }
        let trailing_plan = self.make_plan_row(String::new(), true, window, cx);
        self.plan_rows.push(trailing_plan);
    }

    fn on_solution_input_event(
        &mut self,
        entity_id: EntityId,
        event: &TextInputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pos) = self
            .solution_rows
            .iter()
            .position(|r| r.input.entity_id() == entity_id)
        else {
            return;
        };

        match event {
            TextInputEvent::Changed(val) => {
                if pos == self.active_problem.solutions.len() {
                    if !val.trim().is_empty() {
                        let new_sol = Solution::new(val.clone());
                        let eval = self.make_eval_inputs_for_solution(&new_sol, window, cx);
                        self.active_problem.solutions.push(new_sol);
                        self.eval_inputs.push(eval);
                        self.solution_rows[pos]
                            .input
                            .update(cx, |i, cx| i.set_placeholder("Possible solution", cx));
                        let next_trailing =
                            self.make_solution_row(String::new(), true, window, cx);
                        self.solution_rows.push(next_trailing);
                        self.dirty = true;
                        self.status_message = None;
                        let current_input = self.solution_rows[pos].input.clone();
                        self.scroll_wizard_input_into_view(&current_input, window, cx);
                        cx.notify();
                    }
                } else if let Some(sol) = self.active_problem.solutions.get_mut(pos) {
                    let old_title = sol.title.clone();
                    sol.title = val.clone();
                    if self.active_problem.chosen_solution.as_deref() == Some(old_title.as_str()) {
                        self.active_problem.chosen_solution = Some(val.clone());
                    }
                    self.dirty = true;
                    self.status_message = None;
                    let current_input = self.solution_rows[pos].input.clone();
                    self.scroll_wizard_input_into_view(&current_input, window, cx);
                    cx.notify();
                }
            }
            TextInputEvent::Submitted(_) => {
                self.save_active_problem(cx);
                if let Some(next_row) = self.solution_rows.get(pos + 1) {
                    let next_input = next_row.input.clone();
                    window.focus(&next_input.focus_handle(cx));
                    self.scroll_wizard_input_into_view(&next_input, window, cx);
                }
            }
            TextInputEvent::BackspaceEmpty => {
                if pos < self.active_problem.solutions.len() {
                    self.remove_solution(pos, cx);
                    let focus_idx = pos.saturating_sub(1);
                    if let Some(row) = self.solution_rows.get(focus_idx) {
                        let prev_input = row.input.clone();
                        window.focus(&prev_input.focus_handle(cx));
                        self.scroll_wizard_input_into_view(&prev_input, window, cx);
                    }
                }
            }
        }
    }

    fn on_pro_input_event(
        &mut self,
        entity_id: EntityId,
        event: &TextInputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((sol_idx, pos)) = self.eval_inputs.iter().enumerate().find_map(|(s_idx, eval)| {
            eval.pro_rows
                .iter()
                .position(|r| r.input.entity_id() == entity_id)
                .map(|p_idx| (s_idx, p_idx))
        }) else {
            return;
        };

        match event {
            TextInputEvent::Changed(val) => {
                let committed_len = self
                    .active_problem
                    .solutions
                    .get(sol_idx)
                    .map(|s| s.pros.len())
                    .unwrap_or(0);
                if pos == committed_len {
                    if !val.trim().is_empty()
                        && let Some(sol) = self.active_problem.solutions.get_mut(sol_idx)
                    {
                        sol.pros.push(val.clone());
                        self.eval_inputs[sol_idx].pro_rows[pos]
                            .input
                            .update(cx, |i, cx| i.set_placeholder("Pro", cx));
                        let next_trailing = self.make_pro_row(String::new(), true, window, cx);
                        self.eval_inputs[sol_idx].pro_rows.push(next_trailing);
                        self.dirty = true;
                        self.status_message = None;
                        let current_input = self.eval_inputs[sol_idx].pro_rows[pos].input.clone();
                        self.scroll_wizard_input_into_view(&current_input, window, cx);
                        cx.notify();
                    }
                } else if let Some(sol) = self.active_problem.solutions.get_mut(sol_idx)
                    && let Some(slot) = sol.pros.get_mut(pos)
                {
                    *slot = val.clone();
                    self.dirty = true;
                    self.status_message = None;
                    let current_input = self.eval_inputs[sol_idx].pro_rows[pos].input.clone();
                    self.scroll_wizard_input_into_view(&current_input, window, cx);
                    cx.notify();
                }
            }
            TextInputEvent::Submitted(_) => {
                self.save_active_problem(cx);
                if let Some(next_row) = self.eval_inputs[sol_idx].pro_rows.get(pos + 1) {
                    let next_input = next_row.input.clone();
                    window.focus(&next_input.focus_handle(cx));
                    self.scroll_wizard_input_into_view(&next_input, window, cx);
                }
            }
            TextInputEvent::BackspaceEmpty => {
                let committed_len = self
                    .active_problem
                    .solutions
                    .get(sol_idx)
                    .map(|s| s.pros.len())
                    .unwrap_or(0);
                if pos < committed_len {
                    self.remove_pro(sol_idx, pos, cx);
                    let focus_idx = pos.saturating_sub(1);
                    if let Some(row) = self.eval_inputs[sol_idx].pro_rows.get(focus_idx) {
                        let prev_input = row.input.clone();
                        window.focus(&prev_input.focus_handle(cx));
                        self.scroll_wizard_input_into_view(&prev_input, window, cx);
                    }
                }
            }
        }
    }

    fn on_con_input_event(
        &mut self,
        entity_id: EntityId,
        event: &TextInputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((sol_idx, pos)) = self.eval_inputs.iter().enumerate().find_map(|(s_idx, eval)| {
            eval.con_rows
                .iter()
                .position(|r| r.input.entity_id() == entity_id)
                .map(|c_idx| (s_idx, c_idx))
        }) else {
            return;
        };

        match event {
            TextInputEvent::Changed(val) => {
                let committed_len = self
                    .active_problem
                    .solutions
                    .get(sol_idx)
                    .map(|s| s.cons.len())
                    .unwrap_or(0);
                if pos == committed_len {
                    if !val.trim().is_empty()
                        && let Some(sol) = self.active_problem.solutions.get_mut(sol_idx)
                    {
                        sol.cons.push(val.clone());
                        self.eval_inputs[sol_idx].con_rows[pos]
                            .input
                            .update(cx, |i, cx| i.set_placeholder("Con", cx));
                        let next_trailing = self.make_con_row(String::new(), true, window, cx);
                        self.eval_inputs[sol_idx].con_rows.push(next_trailing);
                        self.dirty = true;
                        self.status_message = None;
                        let current_input = self.eval_inputs[sol_idx].con_rows[pos].input.clone();
                        self.scroll_wizard_input_into_view(&current_input, window, cx);
                        cx.notify();
                    }
                } else if let Some(sol) = self.active_problem.solutions.get_mut(sol_idx)
                    && let Some(slot) = sol.cons.get_mut(pos)
                {
                    *slot = val.clone();
                    self.dirty = true;
                    self.status_message = None;
                    let current_input = self.eval_inputs[sol_idx].con_rows[pos].input.clone();
                    self.scroll_wizard_input_into_view(&current_input, window, cx);
                    cx.notify();
                }
            }
            TextInputEvent::Submitted(_) => {
                self.save_active_problem(cx);
                if let Some(next_row) = self.eval_inputs[sol_idx].con_rows.get(pos + 1) {
                    let next_input = next_row.input.clone();
                    window.focus(&next_input.focus_handle(cx));
                    self.scroll_wizard_input_into_view(&next_input, window, cx);
                }
            }
            TextInputEvent::BackspaceEmpty => {
                let committed_len = self
                    .active_problem
                    .solutions
                    .get(sol_idx)
                    .map(|s| s.cons.len())
                    .unwrap_or(0);
                if pos < committed_len {
                    self.remove_con(sol_idx, pos, cx);
                    let focus_idx = pos.saturating_sub(1);
                    if let Some(row) = self.eval_inputs[sol_idx].con_rows.get(focus_idx) {
                        let prev_input = row.input.clone();
                        window.focus(&prev_input.focus_handle(cx));
                        self.scroll_wizard_input_into_view(&prev_input, window, cx);
                    }
                }
            }
        }
    }

    fn on_plan_input_event(
        &mut self,
        entity_id: EntityId,
        event: &TextInputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pos) = self
            .plan_rows
            .iter()
            .position(|r| r.input.entity_id() == entity_id)
        else {
            return;
        };

        match event {
            TextInputEvent::Changed(val) => {
                if pos == self.active_problem.plan.len() {
                    if !val.trim().is_empty() {
                        self.active_problem.plan.push(val.clone());
                        self.plan_rows[pos]
                            .input
                            .update(cx, |i, cx| i.set_placeholder("Plan step", cx));
                        let next_trailing = self.make_plan_row(String::new(), true, window, cx);
                        self.plan_rows.push(next_trailing);
                        self.dirty = true;
                        self.status_message = None;
                        let current_input = self.plan_rows[pos].input.clone();
                        self.scroll_wizard_input_into_view(&current_input, window, cx);
                        cx.notify();
                    }
                } else if let Some(slot) = self.active_problem.plan.get_mut(pos) {
                    *slot = val.clone();
                    self.dirty = true;
                    self.status_message = None;
                    let current_input = self.plan_rows[pos].input.clone();
                    self.scroll_wizard_input_into_view(&current_input, window, cx);
                    cx.notify();
                }
            }
            TextInputEvent::Submitted(_) => {
                self.save_active_problem(cx);
                if let Some(next_row) = self.plan_rows.get(pos + 1) {
                    let next_input = next_row.input.clone();
                    window.focus(&next_input.focus_handle(cx));
                    self.scroll_wizard_input_into_view(&next_input, window, cx);
                }
            }
            TextInputEvent::BackspaceEmpty => {
                if pos < self.active_problem.plan.len() {
                    self.remove_plan_step(pos, cx);
                    let focus_idx = pos.saturating_sub(1);
                    if let Some(row) = self.plan_rows.get(focus_idx) {
                        let prev_input = row.input.clone();
                        window.focus(&prev_input.focus_handle(cx));
                        self.scroll_wizard_input_into_view(&prev_input, window, cx);
                    }
                }
            }
        }
    }

    fn has_meaningful_content(&self) -> bool {
        !self.active_problem.title.trim().is_empty()
            || self
                .active_problem
                .solutions
                .iter()
                .any(|s| !s.title.trim().is_empty())
            || self.active_problem.is_solved()
            || self
                .active_problem
                .plan
                .iter()
                .any(|p| !p.trim().is_empty())
    }

    fn save_if_needed(&mut self, cx: &mut Context<Self>) {
        if self.view_mode != ViewMode::Wizard {
            return;
        }
        if self.dirty || (self.active_path.is_none() && self.has_meaningful_content()) {
            self.save_active_problem(cx);
        }
    }

    /// Persist a normalised snapshot of the active problem without disturbing live input rows.
    fn save_active_problem(&mut self, cx: &mut Context<Self>) {
        if !self.has_meaningful_content() && self.active_path.is_none() {
            return;
        }
        let mut to_save = self.active_problem.clone();
        match self.repo.save(&mut to_save, self.active_path.as_deref()) {
            Ok(saved_path) => {
                self.active_path = Some(saved_path);
                self.active_problem.updated_at = to_save.updated_at;
                self.active_problem.solved_at = to_save.solved_at;
                self.dirty = false;
                self.error_message = None;
                self.status_message = Some("Saved".to_string());
                self.reload_problems(cx);
            }
            Err(err) => {
                self.error_message = Some(format!("Save failed: {err}"));
            }
        }
        cx.notify();
    }

    fn go_to_step(&mut self, step: WizardStep, window: &mut Window, cx: &mut Context<Self>) {
        self.active_problem.normalise();
        self.save_active_problem(cx);
        self.current_step = step;
        self.show_problem_options = false;
        self.confirm_delete = false;
        self.wizard_scroll_handle.set_offset(point(px(0.), px(0.)));
        self.rebuild_problem_inputs(window, cx);
        self.focus_step_input(window, cx);
        cx.notify();
    }

    fn remove_solution(&mut self, sol_idx: usize, cx: &mut Context<Self>) {
        if sol_idx >= self.active_problem.solutions.len() {
            return;
        }
        let removed = self.active_problem.solutions.remove(sol_idx);
        if sol_idx < self.solution_rows.len() {
            self.solution_rows.remove(sol_idx);
        }
        if sol_idx < self.eval_inputs.len() {
            self.eval_inputs.remove(sol_idx);
        }
        if self.active_problem.chosen_solution.as_deref() == Some(removed.title.as_str()) {
            self.active_problem.chosen_solution = None;
        }
        self.dirty = true;
        self.save_active_problem(cx);
        cx.notify();
    }

    fn remove_pro(&mut self, sol_idx: usize, pro_idx: usize, cx: &mut Context<Self>) {
        if let Some(sol) = self.active_problem.solutions.get_mut(sol_idx)
            && pro_idx < sol.pros.len()
        {
            sol.pros.remove(pro_idx);
            if let Some(eval) = self.eval_inputs.get_mut(sol_idx)
                && pro_idx < eval.pro_rows.len()
            {
                eval.pro_rows.remove(pro_idx);
            }
            self.dirty = true;
            self.save_active_problem(cx);
            cx.notify();
        }
    }

    fn remove_con(&mut self, sol_idx: usize, con_idx: usize, cx: &mut Context<Self>) {
        if let Some(sol) = self.active_problem.solutions.get_mut(sol_idx)
            && con_idx < sol.cons.len()
        {
            sol.cons.remove(con_idx);
            if let Some(eval) = self.eval_inputs.get_mut(sol_idx)
                && con_idx < eval.con_rows.len()
            {
                eval.con_rows.remove(con_idx);
            }
            self.dirty = true;
            self.save_active_problem(cx);
            cx.notify();
        }
    }

    fn choose_solution(&mut self, title: String, cx: &mut Context<Self>) {
        self.active_problem.chosen_solution = Some(title);
        self.dirty = true;
        self.save_active_problem(cx);
        cx.notify();
    }

    fn remove_plan_step(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx < self.active_problem.plan.len() {
            self.active_problem.plan.remove(idx);
            if idx < self.plan_rows.len() {
                self.plan_rows.remove(idx);
            }
            self.dirty = true;
            self.save_active_problem(cx);
            cx.notify();
        }
    }

    fn move_plan_step(&mut self, idx: usize, delta: isize, cx: &mut Context<Self>) {
        let target = idx as isize + delta;
        if target < 0 || target as usize >= self.active_problem.plan.len() {
            return;
        }
        let target = target as usize;
        self.active_problem.plan.swap(idx, target);
        self.plan_rows.swap(idx, target);
        self.dirty = true;
        self.save_active_problem(cx);
        cx.notify();
    }

    fn delete_active_problem(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.active_path.take()
            && let Err(err) = self.repo.delete(&path)
        {
            self.error_message = Some(format!("Failed to delete file: {err}"));
            cx.notify();
            return;
        }
        self.active_problem = Problem::new();
        self.show_problem_options = false;
        self.confirm_delete = false;
        self.dirty = false;
        self.status_message = Some("Problem deleted".to_string());
        self.view_mode = ViewMode::Welcome;
        self.reload_problems(cx);
    }

    fn open_problem_options(&mut self, cx: &mut Context<Self>) {
        self.save_if_needed(cx);
        self.confirm_delete = false;
        self.show_problem_options = true;
        cx.notify();
    }

    fn close_problem_options(&mut self, cx: &mut Context<Self>) {
        self.show_problem_options = false;
        self.confirm_delete = false;
        cx.notify();
    }

    fn suggested_export_stem(&self) -> String {
        if let Some(path) = self.active_path.as_ref()
            && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
        {
            return stem.to_string();
        }
        build_filename(&self.active_problem)
            .strip_suffix(".md")
            .unwrap_or("soulution-export")
            .to_string()
    }

    fn set_transient_status(
        &mut self,
        message: impl Into<String>,
        seconds: u64,
        cx: &mut Context<Self>,
    ) {
        self.status_generation = self.status_generation.wrapping_add(1);
        let gen_id = self.status_generation;
        self.status_message = Some(message.into());
        cx.notify();

        let timer = cx
            .background_executor()
            .timer(Duration::from_secs(seconds));
        cx.spawn(async move |this, cx| {
            timer.await;
            let _ = this.update(cx, |this, cx| {
                if this.status_generation == gen_id {
                    this.status_message = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn prompt_export_markdown(&mut self, cx: &mut Context<Self>) {
        self.save_if_needed(cx);
        let suggested = format!("{}.md", self.suggested_export_stem());
        let dir = self.repo.dir().to_path_buf();
        let snapshot = self.active_problem.clone();
        let receiver = cx.prompt_for_new_path(&dir, Some(&suggested));

        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut dest))) = receiver.await {
                if dest.extension().is_none() {
                    dest.set_extension("md");
                }
                let result = export_markdown(&snapshot, &dest);
                let _ = this.update(cx, |this, cx| {
                    match result {
                        Ok(()) => {
                            this.error_message = None;
                            this.show_problem_options = false;
                            this.confirm_delete = false;
                            this.set_transient_status("Export Complete", 10, cx);
                        }
                        Err(err) => {
                            this.error_message = Some(format!("Markdown export failed: {err}"));
                            cx.notify();
                        }
                    }
                });
            }
        })
        .detach();
    }

    fn prompt_export_pdf(&mut self, cx: &mut Context<Self>) {
        self.save_if_needed(cx);
        let suggested = format!("{}.pdf", self.suggested_export_stem());
        let dir = self.repo.dir().to_path_buf();
        let snapshot = self.active_problem.clone();
        let receiver = cx.prompt_for_new_path(&dir, Some(&suggested));

        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut dest))) = receiver.await {
                if dest.extension().is_none() {
                    dest.set_extension("pdf");
                }
                let result = export_pdf(&snapshot, &dest);
                let _ = this.update(cx, |this, cx| {
                    match result {
                        Ok(()) => {
                            this.error_message = None;
                            this.show_problem_options = false;
                            this.confirm_delete = false;
                            this.set_transient_status("Export Complete", 10, cx);
                        }
                        Err(err) => {
                            this.error_message = Some(format!("PDF export failed: {err}"));
                            cx.notify();
                        }
                    }
                });
            }
        })
        .detach();
    }

    fn open_settings(&mut self, cx: &mut Context<Self>) {
        self.save_if_needed(cx);
        let current = self.repo.dir().to_string_lossy().to_string();
        self.settings_dir_input
            .update(cx, |input, cx| input.set_text(current, cx));
        self.view_mode = ViewMode::Settings;
        self.show_problem_options = false;
        self.confirm_delete = false;
        cx.notify();
    }

    fn apply_storage_dir_string(&mut self, raw: &str, cx: &mut Context<Self>) {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            self.error_message = Some("Folder path cannot be empty.".to_string());
            cx.notify();
            return;
        }
        let expanded = expand_tilde(&PathBuf::from(trimmed));
        self.set_storage_dir(expanded, cx);
    }

    fn set_storage_dir(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        self.cli_dir_override = None;
        if let Err(err) = self.config.set_storage_dir(dir.clone()) {
            self.error_message = Some(format!(
                "Saved folder in session, but failed to persist config: {err}"
            ));
        } else {
            self.error_message = None;
            self.status_message = Some(format!("Folder set to {}", dir.display()));
        }
        self.repo = ProblemRepository::new(dir.clone());
        let _ = self.repo.ensure_dir();
        self.settings_dir_input.update(cx, |input, cx| {
            input.set_text(dir.to_string_lossy().to_string(), cx);
        });
        self.active_path = None;
        self.reload_problems(cx);
    }

    fn browse_for_folder(&mut self, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose Soulution Markdown Folder".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = receiver.await
                && let Some(chosen) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| {
                    this.set_storage_dir(chosen, cx);
                });
            }
        })
        .detach();
    }

    fn render_sidebar(&self, theme: Theme, cx: &mut Context<Self>) -> Div {
        let now = Utc::now();
        let active_id = if self.view_mode == ViewMode::Wizard {
            Some(self.active_problem.id.as_str())
        } else {
            None
        };
        let storage_display = self.repo.dir().to_string_lossy().to_string();
        let warning_count = self.warnings.len();

        div()
            .w(px(290.))
            .h_full()
            .flex()
            .flex_col()
            .bg(theme.bg_sidebar)
            .border_r_1()
            .border_color(theme.border)
            // Brand header banner
            .child(
                div()
                    .w_full()
                    .px_4()
                    .py_4()
                    .bg(theme.brand_gradient())
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                img(EmbeddedAssets::image_source("logo-icon-inversed.svg"))
                                    .w(px(34.))
                                    .h(px(42.))
                                    .object_fit(ObjectFit::Contain),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_size(px(18.))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(theme.text_on_brand)
                                            .child("Soulution"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .text_color(theme.text_on_brand.opacity(0.85))
                                            .child("Structured problem solving"),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .id("sidebar-refresh-btn")
                            .px_2()
                            .py_1()
                            .rounded(px(6.))
                            .bg(theme.text_on_brand.opacity(0.16))
                            .hover(|s| s.bg(theme.text_on_brand.opacity(0.28)).cursor_pointer())
                            .text_size(px(12.))
                            .text_color(theme.text_on_brand)
                            .child("↻")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.reload_problems(cx);
                                this.status_message = Some("Reloaded from disk".to_string());
                                cx.notify();
                            })),
                    ),
            )
            // New problem button
            .child(
                div().p_3().border_b_1().border_color(theme.border).child(
                    div()
                        .id("new-problem-btn")
                        .w_full()
                        .py_2()
                        .px_3()
                        .rounded(px(6.))
                        .bg(theme.brand_button_gradient())
                        .text_color(theme.text_on_brand)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(14.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .hover(|s| s.opacity(0.92).cursor_pointer())
                        .child("+ Solve a new problem")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.start_new_problem(window, cx);
                        })),
                ),
            )
            // Problems list with visible scrollbar
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("sidebar-problem-list")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.sidebar_scroll_handle)
                            .on_scroll_wheel(cx.listener(|_, _, _, cx| {
                                cx.notify();
                            }))
                            .p_2()
                            .pr_3()
                            .flex()
                            .flex_col()
                            .gap_1()
                    .when(self.entries.is_empty(), |el| {
                        el.child(
                            div()
                                .px_3()
                                .py_6()
                                .text_size(px(13.))
                                .text_color(theme.text_muted)
                                .child("No saved problems yet. Create your first one above."),
                        )
                    })
                    .children(self.entries.iter().enumerate().map(|(idx, entry)| {
                        let is_selected = active_id == Some(entry.problem.id.as_str());
                        let solved = entry.problem.is_solved();
                        let updated_label = time_ago(entry.problem.updated_at, now);
                        let meta_summary = if solved {
                            if entry.problem.plan.is_empty() {
                                "Solved".to_string()
                            } else {
                                format!(
                                    "Solved · {} step{}",
                                    entry.problem.plan.len(),
                                    if entry.problem.plan.len() == 1 {
                                        ""
                                    } else {
                                        "s"
                                    }
                                )
                            }
                        } else if !entry.problem.solutions.is_empty() {
                            format!(
                                "{} option{}",
                                entry.problem.solutions.len(),
                                if entry.problem.solutions.len() == 1 {
                                    ""
                                } else {
                                    "s"
                                }
                            )
                        } else {
                            "Draft".to_string()
                        };

                        div()
                            .id(("problem-item", idx))
                            .w_full()
                            .px_3()
                            .py_2()
                            .rounded(px(6.))
                            .border_1()
                            .border_color(if is_selected {
                                theme.brand_border
                            } else {
                                gpui::transparent_black()
                            })
                            .bg(if is_selected {
                                theme.brand_tint
                            } else {
                                gpui::transparent_black()
                            })
                            .hover(|s| {
                                s.bg(if is_selected {
                                    theme.brand_tint
                                } else {
                                    theme.bg_surface_hover
                                })
                                .cursor_pointer()
                            })
                            .flex()
                            .flex_col()
                            .gap_1()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_problem(idx, window, cx);
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex_1()
                                            .text_size(px(14.))
                                            .font_weight(if is_selected {
                                                FontWeight::SEMIBOLD
                                            } else {
                                                FontWeight::MEDIUM
                                            })
                                            .text_color(theme.text_primary)
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .child(entry.problem.display_title().to_string()),
                                    )
                                    .when(solved, |el| {
                                        el.child(
                                            div()
                                                .w(px(8.))
                                                .h(px(8.))
                                                .rounded_full()
                                                .bg(theme.success),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .text_size(px(11.))
                                    .text_color(theme.text_muted)
                                    .child(updated_label)
                                    .child(meta_summary),
                            )
                    })),
                    )
                    .when_some(
                        render_vertical_scrollbar(&self.sidebar_scroll_handle, theme),
                        |el, bar| el.child(bar),
                    ),
            )
            // Sidebar footer with storage folder & Settings button
            .child(
                div()
                    .p_3()
                    .border_t_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_col()
                    .gap_2()
                    .when(warning_count > 0, |el| {
                        el.child(
                            div()
                                .id("sidebar-warnings-pill")
                                .px_2()
                                .py_1()
                                .rounded(px(5.))
                                .bg(theme.warning_tint)
                                .text_color(theme.warning)
                                .text_size(px(11.))
                                .hover(|s| s.cursor_pointer())
                                .child(format!(
                                    "⚠ {} file warning{} — inspect in Settings",
                                    warning_count,
                                    if warning_count == 1 { "" } else { "s" }
                                ))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.open_settings(cx);
                                })),
                        )
                    })
                    .child(
                        div()
                            .id("open-settings-btn")
                            .w_full()
                            .px_3()
                            .py_2()
                            .rounded(px(6.))
                            .bg(if self.view_mode == ViewMode::Settings {
                                theme.brand_tint
                            } else {
                                theme.bg_surface
                            })
                            .border_1()
                            .border_color(if self.view_mode == ViewMode::Settings {
                                theme.brand_border
                            } else {
                                theme.border
                            })
                            .hover(|s| s.bg(theme.bg_surface_hover).cursor_pointer())
                            .flex()
                            .flex_col()
                            .gap_1()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_settings(cx);
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.text_primary)
                                    .child("Storage Settings")
                                    .child("⚙"),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(theme.text_muted)
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .child(storage_display),
                            ),
                    ),
            )
    }

    fn render_welcome(&self, theme: Theme, cx: &mut Context<Self>) -> Div {
        let logo_asset = if theme.is_dark {
            "logo-inversed.svg"
        } else {
            "logo.svg"
        };

        div()
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .p_8()
            .child(
                div()
                    .max_w(px(460.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_5()
                    .child(
                        img(EmbeddedAssets::image_source(logo_asset))
                            .w(px(124.))
                            .h(px(124.))
                            .object_fit(ObjectFit::Contain),
                    )
                    .child(
                        div()
                            .text_size(px(28.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.text_primary)
                            .child("Welcome to Soulution"),
                    )
                    .child(
                        div()
                            .text_size(px(15.))
                            .text_color(theme.text_secondary)
                            .text_center()
                            .child(
                                "Structured problem solving helps you step back from a problem and work calmly toward a clear solution — saved offline as plain Markdown files.",
                            ),
                    )
                    .child(
                        div()
                            .id("welcome-start-btn")
                            .mt_2()
                            .px_6()
                            .py_3()
                            .rounded(px(8.))
                            .bg(theme.brand_button_gradient())
                            .text_color(theme.text_on_brand)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(15.))
                            .hover(|s| s.opacity(0.92).cursor_pointer())
                            .child(if self.entries.is_empty() {
                                "Solve your first problem"
                            } else {
                                "Solve a new problem"
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.start_new_problem(window, cx);
                            })),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(theme.text_muted)
                            .child(format!("Markdown folder: {}", self.repo.dir().display())),
                    ),
            )
    }

    fn render_settings(&self, theme: Theme, cx: &mut Context<Self>) -> Div {
        let default_dir = default_storage_dir();
        let problem_count = self.entries.len();

        div()
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .px_8()
                    .py_5()
                    .border_b_1()
                    .border_color(theme.border)
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(20.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.text_primary)
                            .child("Storage Settings"),
                    )
                    .child(
                        div()
                            .id("settings-close-btn")
                            .px_3()
                            .py_1()
                            .rounded(px(6.))
                            .border_1()
                            .border_color(theme.border)
                            .text_size(px(13.))
                            .text_color(theme.text_secondary)
                            .hover(|s| s.bg(theme.bg_surface_hover).cursor_pointer())
                            .child("Close")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.view_mode = if this.active_path.is_some()
                                    || this.has_meaningful_content()
                                {
                                    ViewMode::Wizard
                                } else {
                                    ViewMode::Welcome
                                };
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("settings-body")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.settings_scroll_handle)
                            .on_scroll_wheel(cx.listener(|_, _, _, cx| {
                                cx.notify();
                            }))
                            .p_8()
                            .flex()
                            .flex_col()
                            .items_center()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(640.))
                            .flex()
                            .flex_col()
                            .gap_6()
                            .when_some(self.error_message.as_ref(), |el, msg| {
                                el.child(
                                    div()
                                        .p_3()
                                        .rounded(px(6.))
                                        .bg(theme.danger_tint)
                                        .text_color(theme.danger)
                                        .text_size(px(13.))
                                        .child(msg.clone()),
                                )
                            })
                            .when_some(self.status_message.as_ref(), |el, msg| {
                                el.child(
                                    div()
                                        .p_3()
                                        .rounded(px(6.))
                                        .bg(theme.brand_tint)
                                        .text_color(theme.brand_primary)
                                        .text_size(px(13.))
                                        .child(msg.clone()),
                                )
                            })
                            .child(
                                div()
                                    .p_5()
                                    .rounded(px(8.))
                                    .bg(theme.bg_surface)
                                    .border_1()
                                    .border_color(theme.border)
                                    .flex()
                                    .flex_col()
                                    .gap_4()
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap_1()
                                            .child(
                                                div()
                                                    .text_size(px(15.))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(theme.text_primary)
                                                    .child("Markdown Folder"),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(13.))
                                                    .text_color(theme.text_secondary)
                                                    .child(
                                                        "Each problem is stored as an individual portable .md file with YAML frontmatter. Point this at ~/Documents/Soulution, an Obsidian vault, or a synced folder.",
                                                    ),
                                            ),
                                    )
                                    .child(self.settings_dir_input.clone())
                                    .child(
                                        div()
                                            .flex()
                                            .flex_wrap()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .id("settings-apply-btn")
                                                    .px_4()
                                                    .py_2()
                                                    .rounded(px(6.))
                                                    .bg(theme.brand_button_gradient())
                                                    .text_color(theme.text_on_brand)
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_size(px(13.))
                                                    .hover(|s| s.opacity(0.92).cursor_pointer())
                                                    .child("Apply Path")
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        let val = this
                                                            .settings_dir_input
                                                            .read(cx)
                                                            .text()
                                                            .to_string();
                                                        this.apply_storage_dir_string(&val, cx);
                                                    })),
                                            )
                                            .child(
                                                div()
                                                    .id("settings-browse-btn")
                                                    .px_4()
                                                    .py_2()
                                                    .rounded(px(6.))
                                                    .border_1()
                                                    .border_color(theme.border_strong)
                                                    .bg(theme.bg_surface)
                                                    .text_color(theme.text_primary)
                                                    .text_size(px(13.))
                                                    .hover(|s| {
                                                        s.bg(theme.bg_surface_hover)
                                                            .cursor_pointer()
                                                    })
                                                    .child("Browse Folder…")
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.browse_for_folder(cx);
                                                    })),
                                            )
                                            .child(
                                                div()
                                                    .id("settings-default-btn")
                                                    .px_4()
                                                    .py_2()
                                                    .rounded(px(6.))
                                                    .border_1()
                                                    .border_color(theme.border)
                                                    .text_color(theme.text_secondary)
                                                    .text_size(px(13.))
                                                    .hover(|s| {
                                                        s.bg(theme.bg_surface_hover)
                                                            .cursor_pointer()
                                                    })
                                                    .child("Reset to Default")
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.set_storage_dir(
                                                            default_dir.clone(),
                                                            cx,
                                                        );
                                                    })),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(theme.text_muted)
                                            .child(format!(
                                                "Currently loaded: {} problem{} from {}",
                                                problem_count,
                                                if problem_count == 1 { "" } else { "s" },
                                                self.repo.dir().display()
                                            )),
                                    ),
                            )
                            .when(!self.warnings.is_empty(), |el| {
                                el.child(
                                    div()
                                        .p_5()
                                        .rounded(px(8.))
                                        .bg(theme.warning_tint)
                                        .border_1()
                                        .border_color(theme.warning)
                                        .flex()
                                        .flex_col()
                                        .gap_2()
                                        .child(
                                            div()
                                                .text_size(px(14.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(theme.warning)
                                                .child("Non-fatal File Warnings"),
                                        )
                                        .children(self.warnings.iter().map(|w| {
                                            div()
                                                .text_size(px(12.))
                                                .text_color(theme.text_primary)
                                                .child(format!(
                                                    "• {}: {}",
                                                    w.path.display(),
                                                    w.message
                                                ))
                                        })),
                                )
                            }),
                    ),
                    )
                    .when_some(
                        render_vertical_scrollbar(&self.settings_scroll_handle, theme),
                        |el, bar| el.child(bar),
                    ),
            )
    }

    fn render_step_counter(&self, theme: Theme, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap_3()
            .children(WizardStep::ALL.iter().copied().map(|step| {
                let is_active = step == self.current_step;
                let is_past = step < self.current_step;

                div()
                    .id(("wizard-step", step.number()))
                    .flex()
                    .items_center()
                    .gap_2()
                    .hover(|s| s.cursor_pointer())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.go_to_step(step, window, cx);
                    }))
                    .child(
                        div()
                            .w(px(30.))
                            .h(px(30.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(13.))
                            .font_weight(FontWeight::BOLD)
                            .when(is_active, |el| {
                                el.bg(theme.brand_button_gradient())
                                    .text_color(theme.text_on_brand)
                            })
                            .when(!is_active && is_past, |el| {
                                el.bg(theme.brand_tint)
                                    .border_1()
                                    .border_color(theme.brand_border)
                                    .text_color(theme.brand_primary)
                            })
                            .when(!is_active && !is_past, |el| {
                                el.bg(theme.bg_surface)
                                    .border_1()
                                    .border_color(theme.border_strong)
                                    .text_color(theme.text_secondary)
                            })
                            .child(step.number().to_string()),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(if is_active {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if is_active {
                                theme.text_primary
                            } else {
                                theme.text_muted
                            })
                            .child(step.label()),
                    )
            }))
    }

    fn render_wizard(&self, theme: Theme, cx: &mut Context<Self>) -> Div {
        let step_content = match self.current_step {
            WizardStep::Define => self.render_step_define(theme),
            WizardStep::List => self.render_step_list(theme, cx),
            WizardStep::Evaluate => self.render_step_evaluate(theme, cx),
            WizardStep::Choose => self.render_step_choose(theme, cx),
            WizardStep::Plan => self.render_step_plan(theme, cx),
            WizardStep::Review => self.render_step_review(theme, cx),
        };

        let status_label = if let Some(err) = &self.error_message {
            Some((err.clone(), theme.danger))
        } else if self.dirty {
            Some(("Unsaved changes".to_string(), theme.text_muted))
        } else if let Some(msg) = &self.status_message {
            Some((msg.clone(), theme.success))
        } else if self.active_path.is_some() {
            Some(("Saved as Markdown".to_string(), theme.text_muted))
        } else {
            None
        };

        div()
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            // Top wizard step header
            .child(
                div()
                    .w_full()
                    .px_6()
                    .py_4()
                    .border_b_1()
                    .border_color(theme.border)
                    .bg(theme.bg_app)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .child(self.render_step_counter(theme, cx))
                    .when_some(status_label, |el, (label, color)| {
                        el.child(
                            div()
                                .text_size(px(12.))
                                .text_color(color)
                                .whitespace_nowrap()
                                .child(label),
                        )
                    }),
            )
            // Scrollable step body with visible scrollbar
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("wizard-step-body")
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.wizard_scroll_handle)
                            .on_scroll_wheel(cx.listener(|_, _, _, cx| {
                                cx.notify();
                            }))
                            .px_8()
                            .py_8()
                            .flex()
                            .flex_col()
                            .items_center()
                            .child(div().w_full().max_w(px(720.)).child(step_content)),
                    )
                    .when_some(
                        render_vertical_scrollbar(&self.wizard_scroll_handle, theme),
                        |el, bar| el.child(bar),
                    ),
            )
            // Footer controls
            .child(self.render_wizard_footer(theme, cx))
    }

    fn render_step_define(&self, theme: Theme) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(
                div()
                    .text_size(px(24.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme.text_primary)
                    .child("Define the problem"),
            )
            .child(
                div()
                    .p_5()
                    .rounded(px(8.))
                    .bg(theme.bg_surface)
                    .border_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text_muted)
                            .child("The Problem"),
                    )
                    .child(self.title_input.clone()),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(theme.text_muted)
                    .child("The more narrowly you can define the problem, the better. Press Enter or Next to list possible solutions."),
            )
            .into_any_element()
    }

    fn render_step_list(&self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let committed_count = self.active_problem.solutions.len();

        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(24.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.text_primary)
                            .child("List all possible solutions (even the bad ones)"),
                    )
                    .when(!self.active_problem.title.trim().is_empty(), |el| {
                        el.child(
                            div()
                                .text_size(px(14.))
                                .text_color(theme.text_secondary)
                                .child(format!("Problem: {}", self.active_problem.title.trim())),
                        )
                    }),
            )
            .child(
                div()
                    .p_5()
                    .rounded(px(8.))
                    .bg(theme.bg_surface)
                    .border_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text_muted)
                            .child("Possible solutions"),
                    )
                    .children(self.solution_rows.iter().enumerate().map(|(idx, row)| {
                        let is_trailing = idx >= committed_count;
                        div()
                            .flex()
                            .items_start()
                            .gap_2()
                            .child(
                                div()
                                    .w(px(24.))
                                    .pt(px(8.))
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if is_trailing {
                                        theme.text_muted
                                    } else {
                                        theme.text_secondary
                                    })
                                    .child(format!("{}.", idx + 1)),
                            )
                            .child(div().flex_1().min_w_0().child(row.input.clone()))
                            .child(if !is_trailing {
                                div()
                                    .id(("remove-solution", idx))
                                    .mt(px(4.))
                                    .px_2()
                                    .py_1()
                                    .rounded(px(5.))
                                    .text_color(theme.text_muted)
                                    .hover(|s| {
                                        s.bg(theme.danger_tint)
                                            .text_color(theme.danger)
                                            .cursor_pointer()
                                    })
                                    .child("×")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.remove_solution(idx, cx);
                                    }))
                                    .into_any_element()
                            } else {
                                div().w(px(26.)).into_any_element()
                            })
                    })),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(theme.text_muted)
                    .child("Avoid evaluating the merits of each solution in this step. A new box appears automatically as you type; press Enter to jump to the next line."),
            )
            .into_any_element()
    }

    fn render_step_evaluate(&self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        if self.active_problem.solutions.is_empty() {
            return div()
                .p_6()
                .rounded(px(8.))
                .bg(theme.bg_surface)
                .border_1()
                .border_color(theme.border)
                .flex()
                .flex_col()
                .items_start()
                .gap_3()
                .child(
                    div()
                        .text_size(px(18.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_primary)
                        .child("No solutions to evaluate yet"),
                )
                .child(
                    div()
                        .text_size(px(14.))
                        .text_color(theme.text_secondary)
                        .child("Go back to Step 2 and list at least one possible solution first."),
                )
                .child(
                    div()
                        .id("eval-back-to-list")
                        .px_4()
                        .py_2()
                        .rounded(px(6.))
                        .bg(theme.brand_button_gradient())
                        .text_color(theme.text_on_brand)
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .hover(|s| s.opacity(0.92).cursor_pointer())
                        .child("Go to Step 2: List")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.go_to_step(WizardStep::List, window, cx);
                        })),
                )
                .into_any_element();
        }

        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(24.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.text_primary)
                            .child("Evaluate pros and cons"),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(theme.text_muted)
                            .child("Entries commit automatically as you type — move freely between solutions without losing anything."),
                    ),
            )
            .children(
                self.active_problem
                    .solutions
                    .iter()
                    .enumerate()
                    .map(|(sol_idx, solution)| {
                        let eval = &self.eval_inputs[sol_idx];
                        let committed_pros = solution.pros.len();
                        let committed_cons = solution.cons.len();

                        div()
                            .p_5()
                            .rounded(px(8.))
                            .bg(theme.bg_surface)
                            .border_1()
                            .border_color(theme.border)
                            .flex()
                            .flex_col()
                            .gap_4()
                            .child(
                                div()
                                    .text_size(px(17.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text_primary)
                                    .child(format!("{}. {}", sol_idx + 1, solution.title)),
                            )
                            // Pros subsection
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.success)
                                            .child("Pros"),
                                    )
                                    .children(eval.pro_rows.iter().enumerate().map(
                                        |(pro_idx, row)| {
                                            let is_trailing = pro_idx >= committed_pros;
                                            div()
                                                .flex()
                                                .items_start()
                                                .gap_2()
                                                .child(
                                                    div()
                                                        .pt(px(8.))
                                                        .w(px(14.))
                                                        .text_size(px(13.))
                                                        .text_color(if is_trailing {
                                                            theme.text_muted
                                                        } else {
                                                            theme.success
                                                        })
                                                        .child("+"),
                                                )
                                                .child(
                                                    div().flex_1().min_w_0().child(row.input.clone()),
                                                )
                                                .child(if !is_trailing {
                                                    div()
                                                        .id((
                                                            "remove-pro",
                                                            sol_idx * 1000 + pro_idx,
                                                        ))
                                                        .mt(px(4.))
                                                        .px_2()
                                                        .py_1()
                                                        .rounded(px(5.))
                                                        .text_color(theme.text_muted)
                                                        .hover(|s| {
                                                            s.bg(theme.danger_tint)
                                                                .text_color(theme.danger)
                                                                .cursor_pointer()
                                                        })
                                                        .child("×")
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.remove_pro(
                                                                    sol_idx, pro_idx, cx,
                                                                );
                                                            },
                                                        ))
                                                        .into_any_element()
                                                } else {
                                                    div().w(px(26.)).into_any_element()
                                                })
                                        },
                                    )),
                            )
                            // Cons subsection
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.danger)
                                            .child("Cons"),
                                    )
                                    .children(eval.con_rows.iter().enumerate().map(
                                        |(con_idx, row)| {
                                            let is_trailing = con_idx >= committed_cons;
                                            div()
                                                .flex()
                                                .items_start()
                                                .gap_2()
                                                .child(
                                                    div()
                                                        .pt(px(8.))
                                                        .w(px(14.))
                                                        .text_size(px(13.))
                                                        .text_color(if is_trailing {
                                                            theme.text_muted
                                                        } else {
                                                            theme.danger
                                                        })
                                                        .child("−"),
                                                )
                                                .child(
                                                    div().flex_1().min_w_0().child(row.input.clone()),
                                                )
                                                .child(if !is_trailing {
                                                    div()
                                                        .id((
                                                            "remove-con",
                                                            sol_idx * 1000 + con_idx,
                                                        ))
                                                        .mt(px(4.))
                                                        .px_2()
                                                        .py_1()
                                                        .rounded(px(5.))
                                                        .text_color(theme.text_muted)
                                                        .hover(|s| {
                                                            s.bg(theme.danger_tint)
                                                                .text_color(theme.danger)
                                                                .cursor_pointer()
                                                        })
                                                        .child("×")
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.remove_con(
                                                                    sol_idx, con_idx, cx,
                                                                );
                                                            },
                                                        ))
                                                        .into_any_element()
                                                } else {
                                                    div().w(px(26.)).into_any_element()
                                                })
                                        },
                                    )),
                            )
                    }),
            )
            .into_any_element()
    }

    fn render_step_choose(&self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        if self.active_problem.solutions.is_empty() {
            return div()
                .p_6()
                .rounded(px(8.))
                .bg(theme.bg_surface)
                .border_1()
                .border_color(theme.border)
                .flex()
                .flex_col()
                .items_start()
                .gap_3()
                .child(
                    div()
                        .text_size(px(18.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_primary)
                        .child("No solutions listed yet"),
                )
                .child(
                    div()
                        .text_size(px(14.))
                        .text_color(theme.text_secondary)
                        .child("Add possible solutions in Step 2 before choosing one."),
                )
                .into_any_element();
        }

        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(24.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.text_primary)
                            .child("Choose the best or most practical solution"),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(theme.text_muted)
                            .child("Compare each option's pros and cons below, then click the solution you want to move forward with."),
                    ),
            )
            .children(
                self.active_problem
                    .solutions
                    .iter()
                    .enumerate()
                    .map(|(idx, solution)| {
                        let is_chosen = self.active_problem.chosen_solution.as_deref()
                            == Some(solution.title.as_str());
                        let title_for_click = solution.title.clone();
                        let pros = &solution.pros;
                        let cons = &solution.cons;

                        div()
                            .id(("choose-solution", idx))
                            .rounded(px(8.))
                            .overflow_hidden()
                            .border_1()
                            .border_color(if is_chosen {
                                theme.brand_border
                            } else {
                                theme.border
                            })
                            .bg(theme.bg_surface)
                            .hover(|s| s.border_color(theme.brand_border).cursor_pointer())
                            .flex()
                            .flex_col()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.choose_solution(title_for_click.clone(), cx);
                            }))
                            // Solution title header row
                            .child(
                                div()
                                    .w_full()
                                    .px_4()
                                    .py_3()
                                    .bg(if is_chosen {
                                        theme.brand_tint
                                    } else {
                                        theme.bg_surface
                                    })
                                    .border_b_1()
                                    .border_color(if is_chosen {
                                        theme.brand_border.opacity(0.45)
                                    } else {
                                        theme.border
                                    })
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_3()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .items_center()
                                            .gap_3()
                                            .child(
                                                div()
                                                    .w(px(18.))
                                                    .h(px(18.))
                                                    .flex_shrink_0()
                                                    .rounded_full()
                                                    .border_2()
                                                    .border_color(if is_chosen {
                                                        theme.brand_primary
                                                    } else {
                                                        theme.border_strong
                                                    })
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .when(is_chosen, |el| {
                                                        el.child(
                                                            div()
                                                                .w(px(9.))
                                                                .h(px(9.))
                                                                .rounded_full()
                                                                .bg(theme.brand_primary),
                                                        )
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .text_size(px(16.))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(theme.text_primary)
                                                    .child(solution.title.clone()),
                                            ),
                                    )
                                    .when(is_chosen, |el| {
                                        el.child(
                                            div()
                                                .px_2()
                                                .py(px(2.))
                                                .rounded(px(4.))
                                                .bg(theme.brand_primary)
                                                .text_color(theme.text_on_brand)
                                                .text_size(px(11.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child("Selected"),
                                        )
                                    }),
                            )
                            // 2-column Pros / Cons comparison table
                            .child(
                                div()
                                    .w_full()
                                    .flex()
                                    .flex_row()
                                    // Pros column
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .border_r_1()
                                            .border_color(theme.border)
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .px_4()
                                                    .py_2()
                                                    .bg(theme.bg_sidebar)
                                                    .border_b_1()
                                                    .border_color(theme.border)
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .child(
                                                        div()
                                                            .text_size(px(12.))
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(theme.success)
                                                            .child("Pros"),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(11.))
                                                            .text_color(theme.success)
                                                            .child(pros.len().to_string()),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .p_3()
                                                    .flex()
                                                    .flex_col()
                                                    .gap_2()
                                                    .when(pros.is_empty(), |col| {
                                                        col.child(
                                                            div()
                                                                .text_size(px(13.))
                                                                .text_color(theme.text_muted)
                                                                .child("None listed"),
                                                        )
                                                    })
                                                    .children(pros.iter().map(|pro| {
                                                        div()
                                                            .flex()
                                                            .items_start()
                                                            .gap_2()
                                                            .text_size(px(13.))
                                                            .text_color(theme.text_primary)
                                                            .child(
                                                                div()
                                                                    .text_color(theme.success)
                                                                    .font_weight(FontWeight::BOLD)
                                                                    .child("+"),
                                                            )
                                                            .child(
                                                                div()
                                                                    .flex_1()
                                                                    .min_w_0()
                                                                    .child(pro.clone()),
                                                            )
                                                    })),
                                            ),
                                    )
                                    // Cons column
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .px_4()
                                                    .py_2()
                                                    .bg(theme.bg_sidebar)
                                                    .border_b_1()
                                                    .border_color(theme.border)
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .child(
                                                        div()
                                                            .text_size(px(12.))
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(theme.danger)
                                                            .child("Cons"),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(11.))
                                                            .text_color(theme.danger)
                                                            .child(cons.len().to_string()),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .p_3()
                                                    .flex()
                                                    .flex_col()
                                                    .gap_2()
                                                    .when(cons.is_empty(), |col| {
                                                        col.child(
                                                            div()
                                                                .text_size(px(13.))
                                                                .text_color(theme.text_muted)
                                                                .child("None listed"),
                                                        )
                                                    })
                                                    .children(cons.iter().map(|con| {
                                                        div()
                                                            .flex()
                                                            .items_start()
                                                            .gap_2()
                                                            .text_size(px(13.))
                                                            .text_color(theme.text_primary)
                                                            .child(
                                                                div()
                                                                    .text_color(theme.danger)
                                                                    .font_weight(FontWeight::BOLD)
                                                                    .child("−"),
                                                            )
                                                            .child(
                                                                div()
                                                                    .flex_1()
                                                                    .min_w_0()
                                                                    .child(con.clone()),
                                                            )
                                                    })),
                                            ),
                                    ),
                            )
                    }),
            )
            .into_any_element()
    }

    fn render_step_plan(&self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let committed_count = self.active_problem.plan.len();

        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(
                div()
                    .text_size(px(24.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme.text_primary)
                    .child("Plan how you will carry out the best solution"),
            )
            .when_some(self.active_problem.chosen_solution.as_ref(), |el, chosen| {
                el.child(
                    div()
                        .px_4()
                        .py_3()
                        .rounded(px(8.))
                        .bg(theme.brand_tint)
                        .border_1()
                        .border_color(theme.brand_border)
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_size(px(11.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.brand_primary)
                                .child("CHOSEN SOLUTION"),
                        )
                        .child(
                            div()
                                .text_size(px(15.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text_primary)
                                .child(chosen.clone()),
                        ),
                )
            })
            .child(
                div()
                    .p_5()
                    .rounded(px(8.))
                    .bg(theme.bg_surface)
                    .border_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text_muted)
                            .child("The Plan"),
                    )
                    .children(self.plan_rows.iter().enumerate().map(|(idx, row)| {
                        let is_trailing = idx >= committed_count;
                        div()
                            .flex()
                            .items_start()
                            .gap_2()
                            .child(
                                div()
                                    .w(px(24.))
                                    .pt(px(8.))
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if is_trailing {
                                        theme.text_muted
                                    } else {
                                        theme.text_secondary
                                    })
                                    .child(format!("{}.", idx + 1)),
                            )
                            .child(div().flex_1().min_w_0().child(row.input.clone()))
                            .when(!is_trailing && idx > 0, |el| {
                                el.child(
                                    div()
                                        .id(("plan-up", idx))
                                        .mt(px(4.))
                                        .px_2()
                                        .py_1()
                                        .rounded(px(5.))
                                        .text_size(px(12.))
                                        .text_color(theme.text_muted)
                                        .hover(|s| {
                                            s.bg(theme.bg_surface_hover).cursor_pointer()
                                        })
                                        .child("↑")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.move_plan_step(idx, -1, cx);
                                        })),
                                )
                            })
                            .when(!is_trailing && idx + 1 < committed_count, |el| {
                                el.child(
                                    div()
                                        .id(("plan-down", idx))
                                        .mt(px(4.))
                                        .px_2()
                                        .py_1()
                                        .rounded(px(5.))
                                        .text_size(px(12.))
                                        .text_color(theme.text_muted)
                                        .hover(|s| {
                                            s.bg(theme.bg_surface_hover).cursor_pointer()
                                        })
                                        .child("↓")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.move_plan_step(idx, 1, cx);
                                        })),
                                )
                            })
                            .child(if !is_trailing {
                                div()
                                    .id(("remove-plan", idx))
                                    .mt(px(4.))
                                    .px_2()
                                    .py_1()
                                    .rounded(px(5.))
                                    .text_color(theme.text_muted)
                                    .hover(|s| {
                                        s.bg(theme.danger_tint)
                                            .text_color(theme.danger)
                                            .cursor_pointer()
                                    })
                                    .child("×")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.remove_plan_step(idx, cx);
                                    }))
                                    .into_any_element()
                            } else {
                                div().w(px(26.)).into_any_element()
                            })
                    })),
            )
            .into_any_element()
    }

    fn render_step_review(&self, theme: Theme, _cx: &mut Context<Self>) -> AnyElement {
        let chosen = self
            .active_problem
            .chosen_solution
            .clone()
            .unwrap_or_else(|| "No solution chosen yet".to_string());

        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(
                div()
                    .text_size(px(24.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme.text_primary)
                    .child("Review your solution"),
            )
            .child(
                div()
                    .p_5()
                    .rounded(px(8.))
                    .bg(theme.bg_surface)
                    .border_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text_muted)
                                    .child("PROBLEM"),
                            )
                            .child(
                                div()
                                    .text_size(px(18.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text_primary)
                                    .child(self.active_problem.display_title().to_string()),
                            ),
                    )
                    .child(
                        div()
                            .p_4()
                            .rounded(px(6.))
                            .bg(theme.brand_tint)
                            .border_1()
                            .border_color(theme.brand_border)
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.brand_primary)
                                    .child("CHOSEN SOLUTION"),
                            )
                            .child(
                                div()
                                    .text_size(px(17.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text_primary)
                                    .child(chosen),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text_muted)
                                    .child("ACTION PLAN"),
                            )
                            .when(self.active_problem.plan.is_empty(), |el| {
                                el.child(
                                    div()
                                        .text_size(px(14.))
                                        .text_color(theme.text_muted)
                                        .child("No plan steps added yet."),
                                )
                            })
                            .children(self.active_problem.plan.iter().enumerate().map(
                                |(idx, item)| {
                                    div()
                                        .flex()
                                        .gap_2()
                                        .text_size(px(15.))
                                        .text_color(theme.text_primary)
                                        .child(
                                            div()
                                                .w(px(24.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(theme.brand_primary)
                                                .child(format!("{}.", idx + 1)),
                                        )
                                        .child(div().flex_1().min_w_0().child(item.clone()))
                                },
                            )),
                    ),
            )
            .when_some(self.active_path.as_ref(), |el, path| {
                let extra_note = if !self.active_problem.extra_sections.is_empty()
                    || !self.active_problem.extra_frontmatter.is_empty()
                {
                    " · External Markdown sections/frontmatter preserved"
                } else {
                    ""
                };
                el.child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme.text_muted)
                        .child(format!("Stored at {}{}", path.display(), extra_note)),
                )
            })
            .into_any_element()
    }

    fn render_wizard_footer(&self, theme: Theme, cx: &mut Context<Self>) -> Div {
        let prev_step = self.current_step.prev();
        let next_step = self.current_step.next();

        div()
            .w_full()
            .px_6()
            .py_4()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.bg_app)
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .when_some(prev_step, |el, prev| {
                        el.child(
                            div()
                                .id("wizard-back-btn")
                                .px_5()
                                .py_2()
                                .rounded(px(6.))
                                .bg(theme.bg_surface)
                                .border_1()
                                .border_color(theme.border_strong)
                                .text_color(theme.brand_primary)
                                .font_weight(FontWeight::MEDIUM)
                                .text_size(px(14.))
                                .hover(|s| s.bg(theme.bg_surface_hover).cursor_pointer())
                                .child("← Back")
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.go_to_step(prev, window, cx);
                                })),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .id("wizard-options-btn")
                            .w(px(36.))
                            .h(px(36.))
                            .rounded(px(6.))
                            .bg(theme.bg_surface)
                            .border_1()
                            .border_color(theme.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(16.))
                            .text_color(theme.text_secondary)
                            .hover(|s| {
                                s.bg(theme.bg_surface_hover)
                                    .border_color(theme.border_strong)
                                    .text_color(theme.text_primary)
                                    .cursor_pointer()
                            })
                            .child("⚙")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_problem_options(cx);
                            })),
                    )
                    .child(if let Some(next) = next_step {
                        div()
                            .id("wizard-next-btn")
                            .px_5()
                            .py_2()
                            .rounded(px(6.))
                            .bg(theme.brand_button_gradient())
                            .text_color(theme.text_on_brand)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(14.))
                            .hover(|s| s.opacity(0.92).cursor_pointer())
                            .child("Next →")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.go_to_step(next, window, cx);
                            }))
                    } else {
                        div()
                            .id("wizard-save-done-btn")
                            .px_5()
                            .py_2()
                            .rounded(px(6.))
                            .bg(theme.brand_button_gradient())
                            .text_color(theme.text_on_brand)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(14.))
                            .hover(|s| s.opacity(0.92).cursor_pointer())
                            .child("Save")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.save_active_problem(cx);
                            }))
                    }),
            )
    }

    fn render_problem_options_modal(
        &self,
        theme: Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let saved_path = self.active_path.clone();
        let file_name = saved_path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_string());
        let full_path_str = saved_path.as_ref().map(|p| p.display().to_string());
        let max_body_h = (window.viewport_size().height - px(140.)).max(px(180.));
        let scrollbar = render_vertical_scrollbar(&self.options_scroll_handle, theme);

        div()
            .id("problem-options-backdrop")
            .absolute()
            .inset_0()
            .bg(rgba(0x00000075))
            .flex()
            .items_center()
            .justify_center()
            .p_6()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.close_problem_options(cx);
                }),
            )
            .child(
                div()
                    .id("problem-options-dialog")
                    .w(px(500.))
                    .max_w_full()
                    .rounded(px(10.))
                    .bg(theme.bg_surface)
                    .border_1()
                    .border_color(theme.border_strong)
                    .shadow_lg()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    // Modal header
                    .child(
                        div()
                            .flex_shrink_0()
                            .px_5()
                            .py_4()
                            .bg(theme.bg_sidebar)
                            .border_b_1()
                            .border_color(theme.border)
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(16.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme.text_primary)
                                    .child("Problem Options"),
                            )
                            .child(
                                div()
                                    .id("problem-options-close-btn")
                                    .w(px(28.))
                                    .h(px(28.))
                                    .rounded(px(6.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(14.))
                                    .text_color(theme.text_secondary)
                                    .hover(|s| {
                                        s.bg(theme.bg_surface_hover)
                                            .text_color(theme.text_primary)
                                            .cursor_pointer()
                                    })
                                    .child("✕")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.close_problem_options(cx);
                                    })),
                            ),
                    )
                    // Scrollable modal body with visible scrollbar indicator
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .child(
                                div()
                                    .id("problem-options-body")
                                    .w_full()
                                    .max_h(max_body_h)
                                    .overflow_y_scroll()
                                    .track_scroll(&self.options_scroll_handle)
                                    .on_scroll_wheel(cx.listener(|_, _, _, cx| {
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .w_full()
                                            .p_5()
                                            .pr_6()
                                            .flex()
                                            .flex_col()
                                            .gap_5()
                            // Error banner inside dialog if any
                            .when_some(self.error_message.as_ref(), |el, msg| {
                                el.child(
                                    div()
                                        .p_3()
                                        .rounded(px(6.))
                                        .bg(theme.danger_tint)
                                        .text_color(theme.danger)
                                        .text_size(px(12.))
                                        .child(msg.clone()),
                                )
                            })
                            // Markdown file section
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.text_muted)
                                            .child("MARKDOWN FILE"),
                                    )
                                    .child(
                                        div()
                                            .p_3()
                                            .rounded(px(6.))
                                            .bg(theme.bg_input)
                                            .border_1()
                                            .border_color(theme.border)
                                            .flex()
                                            .flex_col()
                                            .gap_1()
                                            .child(
                                                div()
                                                    .text_size(px(13.))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(theme.text_primary)
                                                    .child(file_name.clone().unwrap_or_else(|| {
                                                        "Not saved to disk yet".to_string()
                                                    })),
                                            )
                                            .when_some(full_path_str, |el, full| {
                                                el.child(
                                                    div()
                                                        .text_size(px(11.))
                                                        .text_color(theme.text_muted)
                                                        .child(full),
                                                )
                                            })
                                            .when_some(saved_path.clone(), |el, path| {
                                                el.child(
                                                    div()
                                                        .mt_1()
                                                        .flex()
                                                        .child(
                                                            div()
                                                                .id("problem-options-reveal-btn")
                                                                .px_2()
                                                                .py_1()
                                                                .rounded(px(5.))
                                                                .border_1()
                                                                .border_color(theme.border)
                                                                .bg(theme.bg_surface)
                                                                .text_size(px(11.))
                                                                .text_color(theme.brand_primary)
                                                                .hover(|s| {
                                                                    s.bg(theme.bg_surface_hover)
                                                                        .cursor_pointer()
                                                                })
                                                                .child("Show in Folder")
                                                                .on_click(move |_, _, cx| {
                                                                    cx.reveal_path(&path);
                                                                }),
                                                        ),
                                                )
                                            }),
                                    ),
                            )
                            // Export section
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.text_muted)
                                            .child("EXPORT"),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .gap_3()
                                            .child(
                                                div()
                                                    .id("export-markdown-btn")
                                                    .flex_1()
                                                    .px_4()
                                                    .py_2()
                                                    .rounded(px(6.))
                                                    .bg(theme.bg_input)
                                                    .border_1()
                                                    .border_color(theme.border_strong)
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .text_size(px(13.))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(theme.text_primary)
                                                    .hover(|s| {
                                                        s.bg(theme.bg_surface_hover)
                                                            .border_color(theme.brand_border)
                                                            .cursor_pointer()
                                                    })
                                                    .child("Export Markdown (.md)")
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.prompt_export_markdown(cx);
                                                    })),
                                            )
                                            .child(
                                                div()
                                                    .id("export-pdf-btn")
                                                    .flex_1()
                                                    .px_4()
                                                    .py_2()
                                                    .rounded(px(6.))
                                                    .bg(theme.brand_button_gradient())
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .text_size(px(13.))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(theme.text_on_brand)
                                                    .hover(|s| s.opacity(0.92).cursor_pointer())
                                                    .child("Export PDF (.pdf)")
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.prompt_export_pdf(cx);
                                                    })),
                                            ),
                                    ),
                            )
                            // Danger zone / Delete section
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .pt_4()
                                    .border_t_1()
                                    .border_color(theme.border)
                                    .flex()
                                    .flex_col()
                                    .gap_3()
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.danger)
                                            .child("DANGER ZONE"),
                                    )
                                    .when(!self.confirm_delete, |el| {
                                        el.child(
                                            div()
                                                .id("modal-delete-btn")
                                                .w_full()
                                                .px_4()
                                                .py_2()
                                                .rounded(px(6.))
                                                .bg(theme.danger_tint)
                                                .border_1()
                                                .border_color(theme.danger.opacity(0.45))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_size(px(13.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(theme.danger)
                                                .hover(|s| {
                                                    s.border_color(theme.danger).cursor_pointer()
                                                })
                                                .child(if saved_path.is_some() {
                                                    "Delete Problem & File…"
                                                } else {
                                                    "Discard Unsaved Draft…"
                                                })
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.confirm_delete = true;
                                                    cx.notify();
                                                })),
                                        )
                                    })
                                    .when(self.confirm_delete, |el| {
                                        let prompt_text = if let Some(name) = file_name.as_ref() {
                                            format!(
                                                "Are you sure you want to permanently delete \"{name}\"? This cannot be undone."
                                            )
                                        } else {
                                            "Are you sure you want to discard this unsaved draft?"
                                                .to_string()
                                        };
                                        el.child(
                                            div()
                                                .p_3()
                                                .rounded(px(6.))
                                                .bg(theme.danger_tint)
                                                .border_1()
                                                .border_color(theme.danger)
                                                .flex()
                                                .flex_col()
                                                .gap_3()
                                                .child(
                                                    div()
                                                        .text_size(px(13.))
                                                        .text_color(theme.text_primary)
                                                        .child(prompt_text),
                                                )
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .justify_end()
                                                        .gap_2()
                                                        .child(
                                                            div()
                                                                .id("modal-cancel-delete-btn")
                                                                .px_3()
                                                                .py_2()
                                                                .rounded(px(6.))
                                                                .bg(theme.bg_surface)
                                                                .border_1()
                                                                .border_color(theme.border_strong)
                                                                .text_size(px(13.))
                                                                .text_color(theme.text_secondary)
                                                                .hover(|s| {
                                                                    s.bg(theme.bg_surface_hover)
                                                                        .cursor_pointer()
                                                                })
                                                                .child("Cancel")
                                                                .on_click(cx.listener(
                                                                    |this, _, _, cx| {
                                                                        this.confirm_delete = false;
                                                                        cx.notify();
                                                                    },
                                                                )),
                                                        )
                                                        .child(
                                                            div()
                                                                .id("modal-confirm-delete-btn")
                                                                .px_4()
                                                                .py_2()
                                                                .rounded(px(6.))
                                                                .bg(theme.danger)
                                                                .text_size(px(13.))
                                                                .font_weight(FontWeight::SEMIBOLD)
                                                                .text_color(theme.text_on_brand)
                                                                .hover(|s| {
                                                                    s.opacity(0.9).cursor_pointer()
                                                                })
                                                                .child(if saved_path.is_some() {
                                                                    "Yes, Delete File"
                                                                } else {
                                                                    "Yes, Discard Draft"
                                                                })
                                                                .on_click(cx.listener(
                                                                    |this, _, _, cx| {
                                                                        this.delete_active_problem(
                                                                            cx,
                                                                        );
                                                                    },
                                                                )),
                                                        ),
                                                ),
                                        )
                                    }),
                            ),
                                    ),
                            )
                            .when_some(scrollbar, |el, bar| el.child(bar)),
                    ),
            )
    }

    fn render_titlebar(
        &self,
        theme: Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_maximized = window.is_maximized();
        let controls = window.window_controls();
        let subtitle = match self.view_mode {
            ViewMode::Wizard => Some(self.active_problem.display_title().to_string()),
            ViewMode::Settings => Some("Storage Settings".to_string()),
            ViewMode::Welcome => None,
        };

        div()
            .id("window-titlebar")
            .w_full()
            .h(px(36.))
            .flex_shrink_0()
            .bg(theme.bg_sidebar)
            .border_b_1()
            .border_color(theme.border)
            .flex()
            .items_center()
            .justify_between()
            .window_control_area(WindowControlArea::Drag)
            .on_mouse_down(MouseButton::Left, |event, window, _| {
                if event.click_count >= 2 {
                    window.zoom_window();
                } else {
                    window.start_window_move();
                }
            })
            .on_mouse_down(MouseButton::Right, |event, window, _| {
                window.show_window_menu(event.position);
            })
            // Left title area (leaves space for macOS traffic lights when applicable)
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .pl(if cfg!(target_os = "macos") {
                        px(76.)
                    } else {
                        px(12.)
                    })
                    .pr_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .overflow_hidden()
                    .child(
                        div()
                            .w(px(20.))
                            .h(px(20.))
                            .rounded(px(5.))
                            .bg(theme.brand_gradient())
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                img(EmbeddedAssets::image_source("logo-icon-inversed.svg"))
                                    .w(px(12.))
                                    .h(px(15.))
                                    .object_fit(ObjectFit::Contain),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_primary)
                            .child("Soulution"),
                    )
                    .when_some(subtitle, |el, sub| {
                        el.child(
                            div()
                                .text_size(px(12.))
                                .text_color(theme.text_muted)
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(format!("— {sub}")),
                        )
                    }),
            )
            // Right window controls (Minimize, Maximize/Restore, Close)
            .when(!cfg!(target_os = "macos"), |el| {
                el.child(
                    div()
                        .h_full()
                        .flex()
                        .items_center()
                        .when(controls.minimize, |bar| {
                            bar.child(
                                div()
                                    .id("window-btn-minimize")
                                    .w(px(44.))
                                    .h_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(13.))
                                    .text_color(theme.text_secondary)
                                    .hover(|s| {
                                        s.bg(theme.bg_surface_hover)
                                            .text_color(theme.text_primary)
                                            .cursor_pointer()
                                    })
                                    .window_control_area(WindowControlArea::Min)
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .on_click(|_, window, _| {
                                        window.minimize_window();
                                    })
                                    .child("─"),
                            )
                        })
                        .when(controls.maximize, |bar| {
                            bar.child(
                                div()
                                    .id("window-btn-maximize")
                                    .w(px(44.))
                                    .h_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(13.))
                                    .text_color(theme.text_secondary)
                                    .hover(|s| {
                                        s.bg(theme.bg_surface_hover)
                                            .text_color(theme.text_primary)
                                            .cursor_pointer()
                                    })
                                    .window_control_area(WindowControlArea::Max)
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .on_click(|_, window, _| {
                                        window.zoom_window();
                                    })
                                    .child(if is_maximized { "❐" } else { "□" }),
                            )
                        })
                        .child(
                            div()
                                .id("window-btn-close")
                                .w(px(46.))
                                .h_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(13.))
                                .text_color(theme.text_secondary)
                                .hover(|s| {
                                    s.bg(theme.danger)
                                        .text_color(theme.text_on_brand)
                                        .cursor_pointer()
                                })
                                .window_control_area(WindowControlArea::Close)
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.save_if_needed(cx);
                                    window.remove_window();
                                }))
                                .child("✕"),
                        ),
                )
            })
    }

    fn render_resize_handles(&self) -> Vec<AnyElement> {
        let edge_size = px(5.);
        let corner_size = px(10.);

        vec![
            div()
                .absolute()
                .top_0()
                .left(corner_size)
                .right(corner_size)
                .h(edge_size)
                .cursor(CursorStyle::ResizeUpDown)
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    cx.stop_propagation();
                    window.start_window_resize(ResizeEdge::Top);
                })
                .into_any_element(),
            div()
                .absolute()
                .bottom_0()
                .left(corner_size)
                .right(corner_size)
                .h(edge_size)
                .cursor(CursorStyle::ResizeUpDown)
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    cx.stop_propagation();
                    window.start_window_resize(ResizeEdge::Bottom);
                })
                .into_any_element(),
            div()
                .absolute()
                .left_0()
                .top(corner_size)
                .bottom(corner_size)
                .w(edge_size)
                .cursor(CursorStyle::ResizeLeftRight)
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    cx.stop_propagation();
                    window.start_window_resize(ResizeEdge::Left);
                })
                .into_any_element(),
            div()
                .absolute()
                .right_0()
                .top(corner_size)
                .bottom(corner_size)
                .w(edge_size)
                .cursor(CursorStyle::ResizeLeftRight)
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    cx.stop_propagation();
                    window.start_window_resize(ResizeEdge::Right);
                })
                .into_any_element(),
            div()
                .absolute()
                .top_0()
                .left_0()
                .w(corner_size)
                .h(corner_size)
                .cursor(CursorStyle::ResizeUpLeftDownRight)
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    cx.stop_propagation();
                    window.start_window_resize(ResizeEdge::TopLeft);
                })
                .into_any_element(),
            div()
                .absolute()
                .top_0()
                .right_0()
                .w(corner_size)
                .h(corner_size)
                .cursor(CursorStyle::ResizeUpRightDownLeft)
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    cx.stop_propagation();
                    window.start_window_resize(ResizeEdge::TopRight);
                })
                .into_any_element(),
            div()
                .absolute()
                .bottom_0()
                .left_0()
                .w(corner_size)
                .h(corner_size)
                .cursor(CursorStyle::ResizeUpRightDownLeft)
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    cx.stop_propagation();
                    window.start_window_resize(ResizeEdge::BottomLeft);
                })
                .into_any_element(),
            div()
                .absolute()
                .bottom_0()
                .right_0()
                .w(corner_size)
                .h(corner_size)
                .cursor(CursorStyle::ResizeUpLeftDownRight)
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    cx.stop_propagation();
                    window.start_window_resize(ResizeEdge::BottomRight);
                })
                .into_any_element(),
        ]
    }
}

impl Render for SoulutionApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::from_appearance(window.appearance());
        let show_resize_handles =
            matches!(window.window_decorations(), Decorations::Client { .. })
                && !window.is_maximized();

        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.bg_app)
            .text_color(theme.text_primary)
            .track_focus(&self.focus_handle(cx))
            .on_action(cx.listener(|this, _: &QuitApp, _, cx| {
                this.save_if_needed(cx);
                cx.quit();
            }))
            .on_action(cx.listener(|this, _: &CloseWindowAction, window, cx| {
                this.save_if_needed(cx);
                window.remove_window();
            }))
            .on_action(cx.listener(|this, _: &NewProblemAction, window, cx| {
                this.start_new_problem(window, cx);
            }))
            .on_action(cx.listener(|this, _: &SaveAction, _, cx| {
                this.save_active_problem(cx);
            }))
            .on_action(cx.listener(|this, _: &TabNextAction, window, cx| {
                this.focus_adjacent_input(true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &TabPrevAction, window, cx| {
                this.focus_adjacent_input(false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &DismissDialogAction, _, cx| {
                if this.show_problem_options {
                    this.close_problem_options(cx);
                }
            }))
            .child(self.render_titlebar(theme, window, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_row()
                    .child(self.render_sidebar(theme, cx))
                    .child(match self.view_mode {
                        ViewMode::Welcome => self.render_welcome(theme, cx),
                        ViewMode::Wizard => self.render_wizard(theme, cx),
                        ViewMode::Settings => self.render_settings(theme, cx),
                    }),
            )
            .when(self.show_problem_options, |el| {
                el.child(self.render_problem_options_modal(theme, window, cx))
            })
            .when(show_resize_handles, |el| {
                el.children(self.render_resize_handles())
            })
    }
}

fn render_vertical_scrollbar(handle: &ScrollHandle, theme: Theme) -> Option<AnyElement> {
    let max_scroll = handle.max_offset().height;
    let viewport_h = handle.bounds().size.height;
    if max_scroll <= px(1.) || viewport_h <= px(1.) {
        return None;
    }

    let content_h = viewport_h + max_scroll;
    let track_h = (viewport_h - px(12.)).max(px(20.));
    let thumb_h = (track_h * (viewport_h / content_h))
        .max(px(28.))
        .min(track_h);
    let scroll_top = (-handle.offset().y).max(px(0.)).min(max_scroll);
    let thumb_top = px(6.) + (scroll_top / max_scroll) * (track_h - thumb_h);

    Some(
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .right(px(4.))
            .w(px(6.))
            .child(
                div()
                    .absolute()
                    .top(thumb_top)
                    .left_0()
                    .w(px(6.))
                    .h(thumb_h)
                    .rounded(px(3.))
                    .bg(theme.border_strong),
            )
            .into_any_element(),
    )
}
