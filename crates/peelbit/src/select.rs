//! Picks labels out of a job for `--labels`.

use std::str::FromStr;

use anyhow::{Result, bail};

/// Label numbers as given to `--labels`, counting from 1, in the order given.
#[derive(Clone, Debug, PartialEq)]
pub struct Selection(Vec<Span>);

/// One part of a selection: a label or a range of labels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Span {
    /// First label, counting from 1.
    first: usize,
    /// Last label, or None for the last label of the job.
    last: Option<usize>,
}

impl FromStr for Selection {
    type Err = String;

    /// Reads a list such as `1,4-9,12-`.
    ///
    /// # Arguments
    ///
    /// * `list` - The value of `--labels`.
    ///
    /// # Errors
    ///
    /// If a part is not a number or a range, is 0, or runs backwards.
    fn from_str(list: &str) -> std::result::Result<Selection, String> {
        list.split(',')
            .map(|part| span(part.trim()))
            .collect::<std::result::Result<_, _>>()
            .map(Selection)
    }
}

/// Reads one part of a `--labels` list.
///
/// # Arguments
///
/// * `part` - `N`, `N-M` or `N-`.
///
/// # Errors
///
/// If the part is not a number or a range, is 0, or runs backwards.
fn span(part: &str) -> std::result::Result<Span, String> {
    let number = |text: &str| match text.trim().parse::<usize>() {
        Ok(0) => Err("labels count from 1".to_string()),
        Ok(n) => Ok(n),
        Err(_) => Err(format!(
            "{part:?} is not a label or a range, such as 3, 4-9 or 6-"
        )),
    };
    let span = match part.split_once('-') {
        None => {
            let n = number(part)?;
            Span {
                first: n,
                last: Some(n),
            }
        }
        Some((first, "")) => Span {
            first: number(first)?,
            last: None,
        },
        Some((first, last)) => Span {
            first: number(first)?,
            last: Some(number(last)?),
        },
    };
    match span.last {
        Some(last) if last < span.first => Err(format!(
            "{part} runs backwards: write {last}-{}",
            span.first
        )),
        _ => Ok(span),
    }
}

impl Selection {
    /// Turns the selection into label indexes, counting from 0.
    ///
    /// # Arguments
    ///
    /// * `count` - Labels in the job.
    ///
    /// # Errors
    ///
    /// If the selection names a label past the last one.
    pub fn pick(&self, count: usize) -> Result<Vec<usize>> {
        let mut picked = Vec::new();
        for span in &self.0 {
            let last = span.last.unwrap_or(count);
            let highest = last.max(span.first);
            if highest > count {
                bail!("--labels asks for label {highest}, and the last label is {count}");
            }
            picked.extend(span.first - 1..last);
        }
        Ok(picked)
    }
}

/// Writes label indexes, counting from 0, as a `--labels` list.
///
/// # Arguments
///
/// * `indexes` - The labels, in order.
pub fn list(indexes: &[usize]) -> String {
    let mut parts = Vec::new();
    let mut rest = indexes;
    while let Some(&first) = rest.first() {
        let run = rest
            .iter()
            .enumerate()
            .take_while(|&(k, &i)| i == first + k)
            .count();
        let last = rest[run - 1];
        parts.push(match run {
            1 => format!("{}", first + 1),
            _ => format!("{}-{}", first + 1, last + 1),
        });
        rest = &rest[run..];
    }
    parts.join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Picks from a list, panicking on errors.
    ///
    /// # Arguments
    ///
    /// * `list` - The value of `--labels`.
    /// * `count` - Labels in the job.
    fn pick(list: &str, count: usize) -> Vec<usize> {
        list.parse::<Selection>().unwrap().pick(count).unwrap()
    }

    #[test]
    fn lists_pick_labels_in_order() {
        assert_eq!(pick("3", 9), [2]);
        assert_eq!(pick("1, 4-6, 8-", 9), [0, 3, 4, 5, 7, 8]);
        assert_eq!(pick("5,2,2", 9), [4, 1, 1]);
        assert_eq!(pick("9-", 9), [8]);
    }

    #[test]
    fn bad_lists_are_refused() {
        for (list, error) in [
            ("0", "count from 1"),
            ("5-3", "write 3-5"),
            ("a", "not a label"),
            ("1,,2", "not a label"),
            ("-4", "not a label"),
        ] {
            let got = list.parse::<Selection>().unwrap_err();
            assert!(got.contains(error), "{list}: {got}");
        }
        for list in ["10", "8-12", "12-"] {
            let got = list.parse::<Selection>().unwrap().pick(9).unwrap_err();
            assert!(got.to_string().contains("last label is 9"), "{list}: {got}");
        }
    }

    #[test]
    fn indexes_are_listed_as_ranges() {
        assert_eq!(list(&[4, 5, 6, 8]), "5-7,9");
        assert_eq!(list(&[2]), "3");
        assert_eq!(list(&[3, 2]), "4,3");
        assert_eq!(list(&[]), "");
    }
}
