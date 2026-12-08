use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde_yaml_ng::Value as YamlValue;
use ulid::Ulid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WizardStep {
    Define = 1,
    List = 2,
    Evaluate = 3,
    Choose = 4,
    Plan = 5,
    Review = 6,
}

impl WizardStep {
    pub const ALL: [WizardStep; 6] = [
        WizardStep::Define,
        WizardStep::List,
        WizardStep::Evaluate,
        WizardStep::Choose,
        WizardStep::Plan,
        WizardStep::Review,
    ];

    pub const fn number(self) -> usize {
        self as usize
    }

    pub const fn label(self) -> &'static str {
        match self {
            WizardStep::Define => "Define",
            WizardStep::List => "List",
            WizardStep::Evaluate => "Evaluate",
            WizardStep::Choose => "Choose",
            WizardStep::Plan => "Plan",
            WizardStep::Review => "Review",
        }
    }

    pub const fn next(self) -> Option<WizardStep> {
        match self {
            WizardStep::Define => Some(WizardStep::List),
            WizardStep::List => Some(WizardStep::Evaluate),
            WizardStep::Evaluate => Some(WizardStep::Choose),
            WizardStep::Choose => Some(WizardStep::Plan),
            WizardStep::Plan => Some(WizardStep::Review),
            WizardStep::Review => None,
        }
    }

    pub const fn prev(self) -> Option<WizardStep> {
        match self {
            WizardStep::Define => None,
            WizardStep::List => Some(WizardStep::Define),
            WizardStep::Evaluate => Some(WizardStep::List),
            WizardStep::Choose => Some(WizardStep::Evaluate),
            WizardStep::Plan => Some(WizardStep::Choose),
            WizardStep::Review => Some(WizardStep::Plan),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Solution {
    pub title: String,
    pub pros: Vec<String>,
    pub cons: Vec<String>,
}

impl Solution {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            pros: Vec::new(),
            cons: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Problem {
    pub id: String,
    pub title: String,
    pub solutions: Vec<Solution>,
    pub chosen_solution: Option<String>,
    pub plan: Vec<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub solved_at: Option<DateTime<Utc>>,
    /// Unknown YAML frontmatter keys preserved verbatim across saves.
    pub extra_frontmatter: BTreeMap<String, YamlValue>,
    /// Unrecognized top-level Markdown sections preserved verbatim across saves.
    pub extra_sections: Vec<String>,
}

impl Problem {
    pub fn new() -> Self {
        let now = Utc::now();
        Self {
            id: Ulid::new().to_string(),
            title: String::new(),
            solutions: Vec::new(),
            chosen_solution: None,
            plan: Vec::new(),
            created_at: now,
            updated_at: now,
            solved_at: None,
            extra_frontmatter: BTreeMap::new(),
            extra_sections: Vec::new(),
        }
    }

    pub fn display_title(&self) -> &str {
        let trimmed = self.title.trim();
        if trimmed.is_empty() {
            "Untitled problem"
        } else {
            trimmed
        }
    }

    pub fn is_solved(&self) -> bool {
        self.chosen_solution
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
    }

    /// Clean empty values and stamp `solved_at` when a solution is chosen for the first time.
    pub fn normalise(&mut self) {
        self.title = collapse_single_line(&self.title);

        for solution in &mut self.solutions {
            solution.title = collapse_single_line(&solution.title);
            solution.pros = solution
                .pros
                .iter()
                .map(|s| collapse_single_line(s))
                .filter(|s| !s.is_empty())
                .collect();
            solution.cons = solution
                .cons
                .iter()
                .map(|s| collapse_single_line(s))
                .filter(|s| !s.is_empty())
                .collect();
        }
        self.solutions.retain(|s| !s.title.is_empty());

        self.chosen_solution = self
            .chosen_solution
            .as_deref()
            .map(collapse_single_line)
            .filter(|s| !s.is_empty());

        self.plan = self
            .plan
            .iter()
            .map(|s| collapse_single_line(s))
            .filter(|s| !s.is_empty())
            .collect();

        if self.chosen_solution.is_some() && self.solved_at.is_none() {
            self.solved_at = Some(Utc::now());
        }
    }

    /// Infer the most helpful wizard step when reopening an existing problem.
    pub fn resume_step(&self) -> WizardStep {
        if self.is_solved() && !self.plan.is_empty() {
            WizardStep::Review
        } else if self.is_solved() {
            WizardStep::Plan
        } else if !self.solutions.is_empty()
            && self
                .solutions
                .iter()
                .any(|s| !s.pros.is_empty() || !s.cons.is_empty())
        {
            WizardStep::Choose
        } else if !self.solutions.is_empty() {
            WizardStep::Evaluate
        } else if !self.title.trim().is_empty() {
            WizardStep::List
        } else {
            WizardStep::Define
        }
    }
}

impl Default for Problem {
    fn default() -> Self {
        Self::new()
    }
}

/// Normalize a single-line plain text field by replacing line breaks/tabs with spaces and trimming.
pub fn collapse_single_line(input: &str) -> String {
    input
        .replace(['\r', '\n', '\t'], " ")
        .trim()
        .to_string()
}

/// Human-friendly relative timestamp for sidebar list items.
pub fn time_ago(timestamp: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let delta = now.signed_duration_since(timestamp);
    let secs = delta.num_seconds();
    if secs < 45 {
        "Just now".to_string()
    } else if secs < 90 {
        "1 minute ago".to_string()
    } else if secs < 3600 {
        format!("{} minutes ago", secs / 60)
    } else if secs < 5400 {
        "1 hour ago".to_string()
    } else if secs < 86_400 {
        format!("{} hours ago", secs / 3600)
    } else if secs < 172_800 {
        "Yesterday".to_string()
    } else if secs < 86_400 * 30 {
        format!("{} days ago", secs / 86_400)
    } else {
        timestamp.format("%b %d, %Y").to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    #[test]
    fn resume_step_matches_progress() {
        let mut p = Problem::new();
        assert_eq!(p.resume_step(), WizardStep::Define);

        p.title = "Pick a database".into();
        assert_eq!(p.resume_step(), WizardStep::List);

        p.solutions.push(Solution::new("Markdown"));
        assert_eq!(p.resume_step(), WizardStep::Evaluate);

        p.solutions[0].pros.push("Portable".into());
        assert_eq!(p.resume_step(), WizardStep::Choose);

        p.chosen_solution = Some("Markdown".into());
        assert_eq!(p.resume_step(), WizardStep::Plan);

        p.plan.push("Write spec".into());
        assert_eq!(p.resume_step(), WizardStep::Review);
    }

    #[test]
    fn normalise_drops_empty_entries_and_sets_solved_at() {
        let mut p = Problem::new();
        p.title = "  My problem\nwith newline ".into();
        p.solutions.push(Solution::new("   "));
        p.solutions.push(Solution {
            title: "Option A".into(),
            pros: vec!["Fast".into(), " ".into()],
            cons: vec!["".into()],
        });
        p.chosen_solution = Some("Option A".into());
        p.normalise();

        assert_eq!(p.title, "My problem with newline");
        assert_eq!(p.solutions.len(), 1);
        assert_eq!(p.solutions[0].pros, vec!["Fast"]);
        assert!(p.solutions[0].cons.is_empty());
        assert!(p.solved_at.is_some());
    }

    #[test]
    fn time_ago_formats_ranges() {
        let now = Utc::now();
        assert_eq!(time_ago(now - Duration::seconds(10), now), "Just now");
        assert_eq!(time_ago(now - Duration::minutes(5), now), "5 minutes ago");
        assert_eq!(time_ago(now - Duration::hours(3), now), "3 hours ago");
        assert_eq!(time_ago(now - Duration::days(1), now), "Yesterday");
        assert_eq!(time_ago(now - Duration::days(6), now), "6 days ago");
    }
}
