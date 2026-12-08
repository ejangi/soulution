use std::cmp::Reverse;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use tempfile::NamedTempFile;

use crate::model::Problem;
use crate::storage::markdown::{
    FileTimestamps, ParseError, parse_markdown, serialize_markdown,
};

#[derive(Debug, Clone)]
pub struct ProblemEntry {
    pub problem: Problem,
    pub path: PathBuf,
}

#[derive(Debug, Clone)]
pub struct LoadWarning {
    pub path: PathBuf,
    pub message: String,
}

#[derive(Debug, Default, Clone)]
pub struct LoadReport {
    pub entries: Vec<ProblemEntry>,
    pub warnings: Vec<LoadWarning>,
}

#[derive(Debug, Clone)]
pub struct ProblemRepository {
    dir: PathBuf,
}

impl ProblemRepository {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn ensure_dir(&self) -> Result<()> {
        fs::create_dir_all(&self.dir).with_context(|| {
            format!(
                "Failed to create problems directory at {}",
                self.dir.display()
            )
        })
    }

    /// Load all Soulution Markdown files from the configured directory, sorted by `updated_at` desc.
    pub fn load_all(&self) -> Result<LoadReport> {
        if !self.dir.exists() {
            return Ok(LoadReport::default());
        }

        let mut report = LoadReport::default();
        let read_dir = fs::read_dir(&self.dir)
            .with_context(|| format!("Failed to read directory {}", self.dir.display()))?;

        for entry_res in read_dir {
            let entry = match entry_res {
                Ok(e) => e,
                Err(err) => {
                    report.warnings.push(LoadWarning {
                        path: self.dir.clone(),
                        message: format!("Failed to inspect directory entry: {err}"),
                    });
                    continue;
                }
            };

            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if file_name.starts_with('.') {
                continue;
            }
            let is_md = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("md"));
            if !is_md {
                continue;
            }

            let content = match fs::read_to_string(&path) {
                Ok(c) => c,
                Err(err) => {
                    report.warnings.push(LoadWarning {
                        path,
                        message: format!("Could not read file as UTF-8: {err}"),
                    });
                    continue;
                }
            };

            let fallback_timestamps = file_timestamps(&path);
            match parse_markdown(&content, fallback_timestamps) {
                Ok(parsed) => {
                    for warning in parsed.warnings {
                        report.warnings.push(LoadWarning {
                            path: path.clone(),
                            message: warning,
                        });
                    }
                    report.entries.push(ProblemEntry {
                        problem: parsed.problem,
                        path,
                    });
                }
                Err(ParseError::NotSoulutionFile) => {
                    // Silently ignore unrelated Markdown files (e.g., README.md in a shared folder).
                }
                Err(err) => {
                    report.warnings.push(LoadWarning {
                        path,
                        message: err.to_string(),
                    });
                }
            }
        }

        report.entries.sort_by_key(|e| {
            (
                Reverse(e.problem.updated_at),
                Reverse(e.problem.created_at),
                e.problem.id.clone(),
            )
        });

        Ok(report)
    }

    /// Normalise, stamp `updated_at`, and atomically persist a problem as a `.md` file.
    pub fn save(&self, problem: &mut Problem, existing_path: Option<&Path>) -> Result<PathBuf> {
        self.ensure_dir()?;
        problem.normalise();
        problem.updated_at = Utc::now();

        let target_path = match existing_path {
            Some(path) if path.parent() == Some(self.dir.as_path()) => path.to_path_buf(),
            _ => self.dir.join(build_filename(problem)),
        };

        let markdown = serialize_markdown(problem)
            .context("Failed to serialize problem to Markdown")?;

        let mut tmp = NamedTempFile::new_in(&self.dir).with_context(|| {
            format!(
                "Failed to create temporary file in {}",
                self.dir.display()
            )
        })?;
        tmp.write_all(markdown.as_bytes())?;
        tmp.flush()?;
        tmp.persist(&target_path).map_err(|e| {
            anyhow::anyhow!(
                "Failed to atomically save {}: {}",
                target_path.display(),
                e.error
            )
        })?;

        Ok(target_path)
    }

    /// Delete a problem file from disk.
    pub fn delete(&self, path: &Path) -> Result<()> {
        if path.exists() {
            fs::remove_file(path)
                .with_context(|| format!("Failed to delete {}", path.display()))?;
        }
        Ok(())
    }
}

pub fn build_filename(problem: &Problem) -> String {
    let date_prefix = problem.created_at.format("%Y-%m-%d");
    let slug = slugify(&problem.title, 48);
    let short_id: String = problem
        .id
        .chars()
        .rev()
        .take(6)
        .collect::<String>()
        .chars()
        .rev()
        .collect::<String>()
        .to_ascii_lowercase();
    format!("{date_prefix}-{slug}-{short_id}.md")
}

fn slugify(input: &str, max_len: usize) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !slug.is_empty() && !prev_dash {
            slug.push('-');
            prev_dash = true;
        }
        if slug.len() >= max_len {
            break;
        }
    }
    let trimmed = slug.trim_end_matches('-');
    if trimmed.is_empty() {
        "untitled".to_string()
    } else {
        trimmed.to_string()
    }
}

fn file_timestamps(path: &Path) -> FileTimestamps {
    let Ok(meta) = fs::metadata(path) else {
        return FileTimestamps::default();
    };
    let created = meta.created().ok().map(DateTime::<Utc>::from);
    let modified = meta.modified().ok().map(DateTime::<Utc>::from);
    FileTimestamps { created, modified }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Solution;
    use tempfile::TempDir;

    #[test]
    fn save_load_and_delete_round_trip() {
        let tmp = TempDir::new().unwrap();
        let repo = ProblemRepository::new(tmp.path().to_path_buf());

        let mut p = Problem::new();
        p.title = "How to learn Rust GPUI?".into();
        p.solutions.push(Solution {
            title: "Build Soulution offline".into(),
            pros: vec!["Real project".into()],
            cons: vec!["Takes focus".into()],
        });
        p.chosen_solution = Some("Build Soulution offline".into());
        p.plan = vec!["Write storage layer".into(), "Build wizard UI".into()];

        let saved_path = repo.save(&mut p, None).unwrap();
        assert!(saved_path.exists());
        assert!(saved_path.to_string_lossy().contains("how-to-learn-rust-gpui"));

        // Updating keeps filename stable
        p.title = "Updated Title".into();
        let updated_path = repo.save(&mut p, Some(&saved_path)).unwrap();
        assert_eq!(updated_path, saved_path);

        // Unrelated Markdown file is ignored cleanly
        fs::write(tmp.path().join("README.md"), "# Notes\nHello\n").unwrap();

        let report = repo.load_all().unwrap();
        assert!(report.warnings.is_empty());
        assert_eq!(report.entries.len(), 1);
        assert_eq!(report.entries[0].problem.id, p.id);
        assert_eq!(report.entries[0].problem.title, "Updated Title");

        repo.delete(&saved_path).unwrap();
        assert!(!saved_path.exists());
        assert!(repo.load_all().unwrap().entries.is_empty());
    }

    #[test]
    fn malformed_file_produces_warning_without_blocking_valid_files() {
        let tmp = TempDir::new().unwrap();
        let repo = ProblemRepository::new(tmp.path().to_path_buf());

        let mut valid = Problem::new();
        valid.title = "Valid problem".into();
        repo.save(&mut valid, None).unwrap();

        fs::write(
            tmp.path().join("broken.md"),
            "---\nschema: [broken\n---\n# Broken\n",
        )
        .unwrap();

        let report = repo.load_all().unwrap();
        assert_eq!(report.entries.len(), 1);
        assert_eq!(report.entries[0].problem.title, "Valid problem");
        assert_eq!(report.warnings.len(), 1);
        assert!(report.warnings[0].path.ends_with("broken.md"));
    }
}
