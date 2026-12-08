use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use serde::{Deserialize, Serialize};
use serde_yaml_ng::Value as YamlValue;
use thiserror::Error;
use ulid::Ulid;

use crate::model::{Problem, Solution, collapse_single_line};

pub const CURRENT_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Error)]
pub enum ParseError {
    #[error("invalid YAML frontmatter: {0}")]
    InvalidFrontmatter(String),
    #[error("unterminated YAML frontmatter delimiter")]
    UnterminatedFrontmatter,
    #[error("not a Soulution document")]
    NotSoulutionFile,
}

#[derive(Debug, Clone)]
pub struct ParsedDocument {
    pub problem: Problem,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct FileTimestamps {
    pub created: Option<DateTime<Utc>>,
    pub modified: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize, Deserialize)]
struct FrontmatterOut {
    schema: u32,
    id: String,
    created: DateTime<Utc>,
    updated: DateTime<Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    solved: Option<DateTime<Utc>>,
    #[serde(flatten)]
    extra: BTreeMap<String, YamlValue>,
}

#[derive(Debug, Default, Deserialize)]
struct RawFrontmatter {
    #[serde(default)]
    schema: Option<u32>,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    created: Option<DateTime<Utc>>,
    #[serde(default)]
    updated: Option<DateTime<Utc>>,
    #[serde(default)]
    solved: Option<DateTime<Utc>>,
    #[serde(flatten)]
    extra: BTreeMap<String, YamlValue>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TopSection {
    Preamble,
    Solutions,
    ChosenSolution,
    Plan,
    Extra { start: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SolutionSubSection {
    None,
    Pros,
    Cons,
    Other,
}

/// Serialize a `Problem` into canonical Schema v1 Markdown with YAML frontmatter.
pub fn serialize_markdown(problem: &Problem) -> Result<String, serde_yaml_ng::Error> {
    let frontmatter = FrontmatterOut {
        schema: CURRENT_SCHEMA_VERSION,
        id: problem.id.clone(),
        created: problem.created_at,
        updated: problem.updated_at,
        solved: problem.solved_at,
        extra: problem.extra_frontmatter.clone(),
    };

    let yaml = serde_yaml_ng::to_string(&frontmatter)?;
    let mut out = String::new();
    out.push_str("---\n");
    out.push_str(yaml.trim_end());
    out.push_str("\n---\n\n");

    let title = collapse_single_line(&problem.title);
    if title.is_empty() {
        out.push_str("#\n");
    } else {
        out.push_str("# ");
        out.push_str(&escape_heading(&title));
        out.push('\n');
    }

    if !problem.solutions.is_empty() {
        out.push_str("\n## Solutions\n");
        for solution in &problem.solutions {
            let sol_title = collapse_single_line(&solution.title);
            if sol_title.is_empty() {
                continue;
            }
            out.push_str("\n### ");
            out.push_str(&escape_heading(&sol_title));
            out.push('\n');

            if !solution.pros.is_empty() {
                out.push_str("\n#### Pros\n");
                for pro in &solution.pros {
                    let clean = collapse_single_line(pro);
                    if !clean.is_empty() {
                        out.push_str("- ");
                        out.push_str(&escape_block_text(&clean));
                        out.push('\n');
                    }
                }
            }

            if !solution.cons.is_empty() {
                out.push_str("\n#### Cons\n");
                for con in &solution.cons {
                    let clean = collapse_single_line(con);
                    if !clean.is_empty() {
                        out.push_str("- ");
                        out.push_str(&escape_block_text(&clean));
                        out.push('\n');
                    }
                }
            }
        }
    }

    if let Some(chosen) = problem
        .chosen_solution
        .as_deref()
        .map(collapse_single_line)
        .filter(|s| !s.is_empty())
    {
        out.push_str("\n## Chosen Solution\n\n");
        out.push_str(&escape_block_text(&chosen));
        out.push('\n');
    }

    let plan_items: Vec<String> = problem
        .plan
        .iter()
        .map(|s| collapse_single_line(s))
        .filter(|s| !s.is_empty())
        .collect();
    if !plan_items.is_empty() {
        out.push_str("\n## Plan\n\n");
        for (idx, item) in plan_items.iter().enumerate() {
            out.push_str(&format!("{}. {}\n", idx + 1, escape_block_text(item)));
        }
    }

    for section in &problem.extra_sections {
        let trimmed = section.trim();
        if !trimmed.is_empty() {
            out.push('\n');
            out.push_str(trimmed);
            out.push('\n');
        }
    }

    Ok(out)
}

/// Parse a Markdown document into a `Problem` using tolerant CommonMark AST parsing.
pub fn parse_markdown(
    input: &str,
    fallback_timestamps: FileTimestamps,
) -> Result<ParsedDocument, ParseError> {
    let normalized = input
        .strip_prefix('\u{feff}')
        .unwrap_or(input)
        .replace("\r\n", "\n")
        .replace('\r', "\n");

    let (frontmatter, body, has_schema_header) = split_frontmatter(&normalized)?;
    let mut warnings = Vec::new();

    if let Some(schema) = frontmatter.schema
        && schema > CURRENT_SCHEMA_VERSION
    {
        warnings.push(format!(
            "File uses newer schema version {schema}; attempting best-effort parse"
        ));
    }

    let mut title = String::new();
    let mut saw_h1 = false;
    let mut solutions: Vec<Solution> = Vec::new();
    let mut chosen_solution: Option<String> = None;
    let mut plan: Vec<String> = Vec::new();
    let mut extra_sections: Vec<String> = Vec::new();
    let mut recognized_section = false;

    let mut top_section = TopSection::Preamble;
    let mut sub_section = SolutionSubSection::None;

    let mut heading_capture: Option<(HeadingLevel, usize, String)> = None;
    let mut item_capture: Option<String> = None;
    let mut paragraph_capture: Option<String> = None;

    let parser = Parser::new_ext(body, Options::empty()).into_offset_iter();

    for (event, range) in parser {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                // Close any active extra section before starting a new H2.
                if level == HeadingLevel::H2
                    && let TopSection::Extra { start } = top_section
                {
                    let slice = body[start..range.start].trim();
                    if !slice.is_empty() {
                        extra_sections.push(slice.to_string());
                    }
                    top_section = TopSection::Preamble;
                }
                heading_capture = Some((level, range.start, String::new()));
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some((level, start_offset, text)) = heading_capture.take() {
                    let clean = collapse_single_line(&text);
                    match level {
                        HeadingLevel::H1 => {
                            if !saw_h1 {
                                title = clean;
                                saw_h1 = true;
                            }
                        }
                        HeadingLevel::H2 => {
                            sub_section = SolutionSubSection::None;
                            match clean.to_ascii_lowercase().as_str() {
                                "solutions" | "possible solutions" => {
                                    top_section = TopSection::Solutions;
                                    recognized_section = true;
                                }
                                "chosen solution" | "solution" => {
                                    top_section = TopSection::ChosenSolution;
                                    recognized_section = true;
                                }
                                "plan" | "the plan" => {
                                    top_section = TopSection::Plan;
                                    recognized_section = true;
                                }
                                _ => {
                                    top_section = TopSection::Extra {
                                        start: start_offset,
                                    };
                                }
                            }
                        }
                        HeadingLevel::H3 => {
                            if top_section == TopSection::Solutions && !clean.is_empty() {
                                solutions.push(Solution::new(clean));
                                sub_section = SolutionSubSection::None;
                            }
                        }
                        HeadingLevel::H4 | HeadingLevel::H5 | HeadingLevel::H6 => {
                            if top_section == TopSection::Solutions {
                                sub_section = match clean.to_ascii_lowercase().as_str() {
                                    "pros" | "pro" => SolutionSubSection::Pros,
                                    "cons" | "con" => SolutionSubSection::Cons,
                                    _ => SolutionSubSection::Other,
                                };
                            }
                        }
                    }
                }
            }
            Event::Start(Tag::Item) => {
                if matches!(
                    top_section,
                    TopSection::Solutions | TopSection::Plan | TopSection::ChosenSolution
                ) {
                    item_capture = Some(String::new());
                }
            }
            Event::End(TagEnd::Item) => {
                if let Some(text) = item_capture.take() {
                    let clean = collapse_single_line(&text);
                    if !clean.is_empty() {
                        match top_section {
                            TopSection::Solutions => {
                                if let Some(current) = solutions.last_mut() {
                                    match sub_section {
                                        SolutionSubSection::Pros => current.pros.push(clean),
                                        SolutionSubSection::Cons => current.cons.push(clean),
                                        SolutionSubSection::None | SolutionSubSection::Other => {}
                                    }
                                }
                            }
                            TopSection::Plan => plan.push(clean),
                            TopSection::ChosenSolution => {
                                if chosen_solution.is_none() {
                                    chosen_solution = Some(clean);
                                }
                            }
                            TopSection::Preamble | TopSection::Extra { .. } => {}
                        }
                    }
                }
            }
            Event::Start(Tag::Paragraph) => {
                if top_section == TopSection::ChosenSolution && item_capture.is_none() {
                    paragraph_capture = Some(String::new());
                }
            }
            Event::End(TagEnd::Paragraph) => {
                if let Some(text) = paragraph_capture.take() {
                    let clean = collapse_single_line(&text);
                    if !clean.is_empty() && chosen_solution.is_none() {
                        chosen_solution = Some(clean);
                    }
                }
            }
            Event::Text(text) | Event::Code(text) | Event::Html(text) | Event::InlineHtml(text) => {
                if let Some((_, _, ref mut buf)) = heading_capture {
                    buf.push_str(&text);
                } else if let Some(ref mut buf) = item_capture {
                    buf.push_str(&text);
                } else if let Some(ref mut buf) = paragraph_capture {
                    buf.push_str(&text);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if let Some((_, _, ref mut buf)) = heading_capture {
                    buf.push(' ');
                } else if let Some(ref mut buf) = item_capture {
                    buf.push(' ');
                } else if let Some(ref mut buf) = paragraph_capture {
                    buf.push(' ');
                }
            }
            _ => {}
        }
    }

    if let TopSection::Extra { start } = top_section {
        let slice = body[start..].trim();
        if !slice.is_empty() {
            extra_sections.push(slice.to_string());
        }
    }

    if !has_schema_header && !(saw_h1 && recognized_section) {
        return Err(ParseError::NotSoulutionFile);
    }

    let now = Utc::now();
    let updated_at = frontmatter
        .updated
        .or(fallback_timestamps.modified)
        .or(frontmatter.created)
        .or(fallback_timestamps.created)
        .unwrap_or(now);
    let created_at = frontmatter
        .created
        .or(fallback_timestamps.created)
        .or(frontmatter.updated)
        .or(fallback_timestamps.modified)
        .unwrap_or(updated_at);

    let id = frontmatter
        .id
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| Ulid::new().to_string());

    let problem = Problem {
        id,
        title,
        solutions,
        chosen_solution,
        plan,
        created_at,
        updated_at,
        solved_at: frontmatter.solved,
        extra_frontmatter: frontmatter.extra,
        extra_sections,
    };

    Ok(ParsedDocument { problem, warnings })
}

fn split_frontmatter(input: &str) -> Result<(RawFrontmatter, &str, bool), ParseError> {
    let mut lines = input.split_inclusive('\n');
    let Some(first_line) = lines.next() else {
        return Ok((RawFrontmatter::default(), input, false));
    };

    if first_line.trim() != "---" {
        return Ok((RawFrontmatter::default(), input, false));
    }

    let yaml_start = first_line.len();
    let mut cursor = yaml_start;
    for line in lines {
        let trimmed = line.trim();
        if trimmed == "---" || trimmed == "..." {
            let yaml_str = &input[yaml_start..cursor];
            let body = &input[cursor + line.len()..];
            let parsed: RawFrontmatter = if yaml_str.trim().is_empty() {
                RawFrontmatter::default()
            } else {
                serde_yaml_ng::from_str(yaml_str)
                    .map_err(|e| ParseError::InvalidFrontmatter(e.to_string()))?
            };
            let has_schema = parsed.schema.is_some();
            return Ok((parsed, body, has_schema));
        }
        cursor += line.len();
    }

    Err(ParseError::UnterminatedFrontmatter)
}

/// Escape inline and block-leading Markdown syntax for single-line text in paragraphs/list items.
fn escape_block_text(text: &str) -> String {
    escape_markdown_line(text, false)
}

/// Escape text inside an ATX heading (`# ...`), additionally protecting trailing `#` characters.
fn escape_heading(text: &str) -> String {
    escape_markdown_line(text, true)
}

fn escape_markdown_line(text: &str, is_heading: bool) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    let bytes = text.as_bytes();

    // Detect ordered list prefix like "12. " or "12) " so we escape the delimiter.
    let ordered_delim_idx = find_ordered_list_delim(bytes);
    let all_equals = !text.is_empty() && text.bytes().all(|b| b == b'=');
    let trailing_hash_start = if is_heading {
        let count = bytes.iter().rev().take_while(|&&b| b == b'#').count();
        bytes.len() - count
    } else {
        bytes.len()
    };

    for (idx, ch) in text.char_indices() {
        if idx == 0 && (matches!(ch, '#' | '-' | '+' | '>' | '~') || all_equals) {
            out.push('\\');
            out.push(ch);
            continue;
        }
        if is_heading && idx >= trailing_hash_start {
            out.push('\\');
            out.push(ch);
            continue;
        }
        if Some(idx) == ordered_delim_idx {
            out.push('\\');
            out.push(ch);
            continue;
        }
        match ch {
            '\\' | '*' | '_' | '`' | '[' | ']' | '<' | '>' => {
                out.push('\\');
                out.push(ch);
            }
            '&' if looks_like_html_entity(&text[idx..]) => {
                out.push_str("\\&");
            }
            _ => out.push(ch),
        }
    }
    out
}

fn find_ordered_list_delim(bytes: &[u8]) -> Option<usize> {
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i > 0 && i <= 9 && i < bytes.len() && (bytes[i] == b'.' || bytes[i] == b')') {
        Some(i)
    } else {
        None
    }
}

fn looks_like_html_entity(slice: &str) -> bool {
    let Some(rest) = slice.strip_prefix('&') else {
        return false;
    };
    let Some(semi_pos) = rest.find(';') else {
        return false;
    };
    if semi_pos == 0 || semi_pos > 32 {
        return false;
    }
    let body = &rest[..semi_pos];
    if let Some(num) = body.strip_prefix('#') {
        if let Some(hex) = num.strip_prefix('x').or_else(|| num.strip_prefix('X')) {
            !hex.is_empty() && hex.bytes().all(|b| b.is_ascii_hexdigit())
        } else {
            !num.is_empty() && num.bytes().all(|b| b.is_ascii_digit())
        }
    } else {
        body.bytes().all(|b| b.is_ascii_alphanumeric())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use proptest::prelude::*;

    fn sample_problem() -> Problem {
        let created = Utc.with_ymd_and_hms(2026, 12, 8, 10, 15, 0).unwrap();
        let updated = Utc.with_ymd_and_hms(2026, 12, 8, 10, 26, 52).unwrap();
        let solved = Utc.with_ymd_and_hms(2026, 12, 8, 10, 25, 10).unwrap();
        let mut extra_frontmatter = BTreeMap::new();
        extra_frontmatter.insert(
            "tags".to_string(),
            YamlValue::Sequence(vec![
                YamlValue::String("architecture".into()),
                YamlValue::String("offline".into()),
            ]),
        );

        Problem {
            id: "01J9X7K2M4P6Q8R0S2T4V6W8Y0".into(),
            title: "How should we store Soulution data offline?".into(),
            solutions: vec![
                Solution {
                    title: "Markdown files with YAML frontmatter".into(),
                    pros: vec![
                        "Portable & human-readable".into(),
                        "Works with Git, Syncthing, and Obsidian".into(),
                    ],
                    cons: vec!["Needs a tolerant parser".into()],
                },
                Solution {
                    title: "SQLite database".into(),
                    pros: vec!["ACID transactions".into()],
                    cons: vec!["Binary file conflicts in cloud sync".into()],
                },
            ],
            chosen_solution: Some("Markdown files with YAML frontmatter".into()),
            plan: vec![
                "Write the storage specification".into(),
                "Implement pulldown-cmark parser".into(),
                "Add proptest round-trip suite".into(),
            ],
            created_at: created,
            updated_at: updated,
            solved_at: Some(solved),
            extra_frontmatter,
            extra_sections: vec![
                "## Notes\n\nKeep these external notes intact.\n\n```rust\nlet x = 1;\n```".into(),
            ],
        }
    }

    #[test]
    fn round_trip_full_document_preserves_everything() {
        let original = sample_problem();
        let md = serialize_markdown(&original).unwrap();
        let parsed = parse_markdown(&md, FileTimestamps::default()).unwrap();
        assert!(parsed.warnings.is_empty());
        assert_eq!(parsed.problem, original);
    }

    #[test]
    fn preserves_external_notes_and_frontmatter_on_resave() {
        let raw = r#"---
schema: 1
id: 01J9X7K2M4P6Q8R0S2T4V6W8Y0
created: 2026-12-08T10:15:00Z
updated: 2026-12-08T10:26:52Z
tags:
  - personal
priority: high
---

# Buy a reliable commuter bike

## Solutions

### Belt-drive hybrid

#### Pros
- Low maintenance

#### Cons
- Higher upfront cost

## Notes

Visited the local shop on Saturday — test rode the **Alfine 8** model.
"#;
        let parsed = parse_markdown(raw, FileTimestamps::default()).unwrap();
        assert_eq!(parsed.problem.extra_frontmatter.len(), 2);
        assert_eq!(parsed.problem.extra_sections.len(), 1);
        assert!(parsed.problem.extra_sections[0].contains("**Alfine 8**"));

        let reserialized = serialize_markdown(&parsed.problem).unwrap();
        let reparsed = parse_markdown(&reserialized, FileTimestamps::default()).unwrap();
        assert_eq!(reparsed.problem, parsed.problem);
    }

    #[test]
    fn skips_unrelated_markdown_files() {
        let readme = "# My Notes\n\nJust some random text without Soulution sections.\n";
        let err = parse_markdown(readme, FileTimestamps::default()).unwrap_err();
        assert!(matches!(err, ParseError::NotSoulutionFile));
    }

    #[test]
    fn tolerates_hand_written_file_without_frontmatter_and_crlf() {
        let raw = "# Pick lunch\r\n\r\n## solutions\r\n\r\n### Ramen\r\n\r\n#### pros\r\n* Warm and tasty\r\n\r\n## plan\r\n\r\n1) Walk to noodle bar\r\n";
        let fallback_time = Utc.with_ymd_and_hms(2026, 5, 1, 12, 0, 0).unwrap();
        let parsed = parse_markdown(
            raw,
            FileTimestamps {
                created: Some(fallback_time),
                modified: Some(fallback_time),
            },
        )
        .unwrap();

        assert_eq!(parsed.problem.title, "Pick lunch");
        assert_eq!(parsed.problem.solutions.len(), 1);
        assert_eq!(parsed.problem.solutions[0].title, "Ramen");
        assert_eq!(parsed.problem.solutions[0].pros, vec!["Warm and tasty"]);
        assert_eq!(parsed.problem.plan, vec!["Walk to noodle bar"]);
        assert_eq!(parsed.problem.updated_at, fallback_time);
    }

    #[test]
    fn reports_invalid_frontmatter_without_panicking() {
        let broken = "---\nschema: [unclosed\n---\n\n# Test\n";
        let err = parse_markdown(broken, FileTimestamps::default()).unwrap_err();
        assert!(matches!(err, ParseError::InvalidFrontmatter(_)));
    }

    #[test]
    fn handles_tricky_markdown_characters_losslessly() {
        let mut p = sample_problem();
        p.title = "#1 Priority: C++ / Rust & *bold* `code` [link](url) <tag> ###".into();
        p.solutions = vec![Solution {
            title: "- Not a list &amp; &#65; \\backslash\\".into(),
            pros: vec![
                "1. Not a nested ordered list".into(),
                "> Not a blockquote".into(),
                "---".into(),
                "===".into(),
            ],
            cons: vec!["Pros & Cons stay readable".into()],
        }];
        p.chosen_solution = Some("- Not a list &amp; &#65; \\backslash\\".into());
        p.plan = vec![
            "1) Still an item with _underscores_ and *stars*".into(),
            "~~~".into(),
            "Unicode & emojis: 解決策 🚀 café — naïve".into(),
        ];
        p.extra_sections.clear();

        let md = serialize_markdown(&p).unwrap();
        // Verify readable prose didn't over-escape plain `&`
        assert!(md.contains("Pros & Cons stay readable"));
        let parsed = parse_markdown(&md, FileTimestamps::default()).unwrap();
        assert_eq!(parsed.problem, p);
    }

    fn single_line_string() -> impl Strategy<Value = String> {
        prop::string::string_regex(r"[A-Za-z0-9 #\-+*_`\[\]<>\\&=.()/!?,:;'~]{1,48}")
            .unwrap()
            .prop_map(|s| collapse_single_line(&s))
            .prop_filter("non-empty after trim", |s| !s.is_empty())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(256))]

        #[test]
        fn proptest_arbitrary_problem_round_trips(
            title in single_line_string(),
            sol_titles in prop::collection::vec(single_line_string(), 0..4),
            pros in prop::collection::vec(single_line_string(), 0..4),
            cons in prop::collection::vec(single_line_string(), 0..4),
            plan in prop::collection::vec(single_line_string(), 0..4),
            choose_first in any::<bool>(),
        ) {
            let now = Utc.with_ymd_and_hms(2026, 12, 8, 10, 0, 0).unwrap();
            let solutions: Vec<Solution> = sol_titles
                .into_iter()
                .enumerate()
                .map(|(i, t)| Solution {
                    title: t,
                    pros: if i == 0 { pros.clone() } else { vec![] },
                    cons: if i == 0 { cons.clone() } else { vec![] },
                })
                .collect();
            let chosen_solution = if choose_first {
                solutions.first().map(|s| s.title.clone())
            } else {
                None
            };
            let solved_at = chosen_solution.as_ref().map(|_| now);

            let problem = Problem {
                id: "01J9X7K2M4P6Q8R0S2T4V6W8Y0".into(),
                title,
                solutions,
                chosen_solution,
                plan,
                created_at: now,
                updated_at: now,
                solved_at,
                extra_frontmatter: BTreeMap::new(),
                extra_sections: Vec::new(),
            };

            let md = serialize_markdown(&problem).unwrap();
            let parsed = parse_markdown(&md, FileTimestamps::default()).unwrap();
            prop_assert_eq!(parsed.problem, problem);
        }
    }
}
