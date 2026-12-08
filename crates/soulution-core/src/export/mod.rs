pub mod pdf;

use std::fs;
use std::io::Write;
use std::path::Path;

use anyhow::{Context, Result};
use tempfile::NamedTempFile;

use crate::model::Problem;
use crate::storage::markdown::serialize_markdown;

pub use pdf::render_pdf_bytes;

/// Export a normalised snapshot of a problem as a portable Markdown file atomically.
pub fn export_markdown(problem: &Problem, dest: &Path) -> Result<()> {
    let mut snapshot = problem.clone();
    snapshot.normalise();
    let content = serialize_markdown(&snapshot).context("Failed to serialize Markdown")?;
    write_bytes_atomic(dest, content.as_bytes())
}

/// Export a problem as a formatted multi-page PDF document atomically.
pub fn export_pdf(problem: &Problem, dest: &Path) -> Result<()> {
    let mut snapshot = problem.clone();
    snapshot.normalise();
    let bytes = render_pdf_bytes(&snapshot);
    write_bytes_atomic(dest, &bytes)
}

fn write_bytes_atomic(dest: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = dest.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create directory {}", parent.display()))?;
        let mut tmp = NamedTempFile::new_in(parent)?;
        tmp.write_all(bytes)?;
        tmp.flush()?;
        tmp.persist(dest)
            .map_err(|e| anyhow::anyhow!("Failed to write {}: {}", dest.display(), e.error))?;
    } else {
        fs::write(dest, bytes)
            .with_context(|| format!("Failed to write {}", dest.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Solution;
    use crate::storage::markdown::{FileTimestamps, parse_markdown};
    use tempfile::TempDir;

    #[test]
    fn export_markdown_and_pdf_create_valid_files() {
        let tmp = TempDir::new().unwrap();
        let mut problem = Problem::new();
        problem.title = "Choose an offline architecture for Soulution".into();
        problem.solutions = vec![
            Solution {
                title: "Portable Markdown files".into(),
                pros: vec![
                    "Human-readable in any text editor".into(),
                    "Works cleanly with Git and Syncthing".into(),
                ],
                cons: vec!["Requires tolerant AST parsing".into()],
            },
            Solution {
                title: "SQLite database".into(),
                pros: vec!["Fast SQL queries".into()],
                cons: vec!["Binary conflicts under folder sync".into()],
            },
        ];
        problem.chosen_solution = Some("Portable Markdown files".into());
        problem.plan = vec![
            "Author storage specification".into(),
            "Implement pulldown-cmark parser".into(),
            "Build GPUI desktop wizard".into(),
        ];

        let md_path = tmp.path().join("export.md");
        export_markdown(&problem, &md_path).unwrap();
        let md_raw = fs::read_to_string(&md_path).unwrap();
        let parsed = parse_markdown(&md_raw, FileTimestamps::default()).unwrap();
        assert_eq!(parsed.problem.title, problem.title);
        assert_eq!(parsed.problem.chosen_solution, problem.chosen_solution);
        assert_eq!(parsed.problem.plan, problem.plan);

        let pdf_path = tmp.path().join("export.pdf");
        export_pdf(&problem, &pdf_path).unwrap();
        let pdf_bytes = fs::read(&pdf_path).unwrap();
        assert!(pdf_bytes.starts_with(b"%PDF-1."));
        assert!(pdf_bytes.ends_with(b"%%EOF\n") || pdf_bytes.windows(5).any(|w| w == b"%%EOF"));
    }
}
