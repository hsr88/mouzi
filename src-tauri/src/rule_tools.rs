use crate::{db, operations, rules};
use chrono::{DateTime, Datelike, Days, Months, Utc};
use serde::{Deserialize, Serialize};
use std::path::Path;
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Comparison {
    Older,
    Newer,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Unit {
    Days,
    Months,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FileAge {
    pub comparison: Comparison,
    pub amount: u32,
    pub unit: Unit,
}

impl FileAge {
    pub fn cutoff(&self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        if !(1..=9999).contains(&self.amount) {
            return None;
        }
        match self.unit {
            Unit::Days => now.checked_sub_days(Days::new(self.amount.into())),
            Unit::Months => now.checked_sub_months(Months::new(self.amount)),
        }
    }

    pub fn matches(&self, modified: DateTime<Utc>, now: DateTime<Utc>) -> bool {
        self.cutoff(now)
            .is_some_and(|cutoff| match self.comparison {
                Comparison::Older => modified < cutoff,
                Comparison::Newer => modified > cutoff,
            })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LetterCase {
    Keep,
    Lower,
    Upper,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Separator {
    Space,
    Underscore,
    Hyphen,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Cleanup {
    pub case: LetterCase,
    pub separator: Separator,
    pub remove: String,
}

impl Cleanup {
    pub fn apply(&self, filename: &str) -> Result<String, String> {
        let path = Path::new(filename);
        let stem = path
            .file_stem()
            .and_then(|part| part.to_str())
            .ok_or("validation.cleanup")?;
        let remove: String = self.remove.nfc().collect();
        let filtered: String = stem.nfc().filter(|ch| !remove.contains(*ch)).collect();
        let text = match self.case {
            LetterCase::Keep => filtered,
            LetterCase::Lower => filtered.to_lowercase(),
            LetterCase::Upper => filtered.to_uppercase(),
        };
        let separator = match self.separator {
            Separator::Space => " ",
            Separator::Underscore => "_",
            Separator::Hyphen => "-",
        };
        let mut result: String = text
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(separator)
            .nfc()
            .collect();
        if result.is_empty() || result.starts_with('.') {
            return Err("validation.cleanup".into());
        }
        if let Some(ext) = path.extension() {
            result.push('.');
            result.push_str(ext.to_str().ok_or("validation.cleanup")?);
        }
        if !operations::safe_filename(&result) || operations::suspicious_name(Path::new(&result)) {
            return Err("validation.cleanup".into());
        }
        Ok(result)
    }
}

pub fn render_date(template: &str, date: DateTime<Utc>) -> String {
    template
        .replace("{year}", &date.format("%Y").to_string())
        .replace("{month}", &date.format("%m").to_string())
        .replace("{day}", &date.format("%d").to_string())
        .replace("{quarter}", &date.quarter().to_string())
}

/// Test the draft in isolation, including disabled drafts. No preview is registered.
#[derive(Debug, Serialize)]
#[serde(tag = "status", content = "destination", rename_all = "lowercase")]
pub enum TestResult {
    NoMatch,
    Ignored,
    Trash,
    Skipped,
    Matched(String),
}

pub fn test_rule(mut rule: db::Rule, path: &Path) -> Result<TestResult, String> {
    rules::validate_rule(&rule)?;
    if !path.is_absolute() || !path.is_file() {
        return Err("validation.file".into());
    }
    let Some(file) = rules::scan_file(path) else {
        return Ok(TestResult::Skipped);
    };
    if file.size == 0 || rules::is_file_ignored_by_mouziignore(path) {
        return Ok(TestResult::Skipped);
    }
    rule.enabled = true;
    if !rules::matches_rule(&file, &rule) {
        return Ok(TestResult::NoMatch);
    }
    if rule.folder_id != 0 {
        let parent = path
            .parent()
            .and_then(|dir| dir.canonicalize().ok())
            .ok_or("validation.file")?;
        let in_folder = db::get_watched_folders()
            .map_err(|e| e.to_string())?
            .iter()
            .any(|folder| {
                folder.id == Some(rule.folder_id)
                    && Path::new(&folder.path)
                        .canonicalize()
                        .is_ok_and(|dir| dir == parent)
            });
        if !in_folder {
            return Ok(TestResult::NoMatch);
        }
    }
    match rule.action.as_str() {
        "ignore" => Ok(TestResult::Ignored),
        "delete" => Ok(TestResult::Trash),
        _ => {
            let target = operations::destination_for(&file, &rule, &mut Default::default())?
                .ok_or("validation.destination")?;
            Ok(TestResult::Matched(target.to_string_lossy().into_owned()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    #[test]
    fn exact_boundary_is_neither_older_nor_newer() {
        let now = Utc.with_ymd_and_hms(2024, 3, 31, 12, 0, 0).unwrap();
        let leap = Utc.with_ymd_and_hms(2024, 2, 29, 12, 0, 0).unwrap();
        let mut age = FileAge {
            comparison: Comparison::Older,
            amount: 1,
            unit: Unit::Months,
        };
        assert_eq!(age.cutoff(now), Some(leap));
        assert!(!age.matches(leap, now));
        assert!(age.matches(leap - chrono::Duration::seconds(1), now));
        age.comparison = Comparison::Newer;
        assert!(!age.matches(leap, now));
        assert!(age.matches(leap + chrono::Duration::seconds(1), now));
        age.unit = Unit::Days;
        assert_eq!(age.cutoff(now), Some(now - chrono::Duration::hours(24)));
        age.amount = 0;
        assert_eq!(age.cutoff(now), None);
        age.amount = u32::MAX;
        assert_eq!(age.cutoff(now), None);
    }

    #[test]
    fn preserves_the_real_extension_and_rejects_unsafe_stems() {
        let mut cleanup = Cleanup {
            case: LetterCase::Lower,
            separator: Separator::Hyphen,
            remove: "!".into(),
        };
        assert_eq!(
            cleanup.apply("  Cafe\u{301}!   Du  Monde.PDF").unwrap(),
            "café-du-monde.PDF"
        );
        assert_eq!(cleanup.apply("Hello World").unwrap(), "hello-world");
        for bad in ["!.txt", "!.hidden.txt", "CON.txt", "report.pdf.exe"] {
            assert!(cleanup.apply(bad).is_err());
        }
        cleanup.case = LetterCase::Upper;
        cleanup.separator = Separator::Underscore;
        assert_eq!(cleanup.apply("x  y.tar.gz").unwrap(), "X_Y.TAR.gz");
    }

    #[test]
    fn date_tokens_include_numeric_quarters() {
        for month in 1..=12 {
            let date = Utc.with_ymd_and_hms(2025, month, 1, 0, 0, 0).unwrap();
            assert_eq!(
                render_date("{year}-Q{quarter}/{month}/{day}", date),
                format!("2025-Q{}/{month:02}/01", (month - 1) / 3 + 1)
            );
        }
    }
}
