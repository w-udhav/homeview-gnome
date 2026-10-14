//! A captured thought: a line of text, `#tags`, and what you were listening to.

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NoteInfo {
    pub text: String,
    pub ts: i64,
    pub tags: Vec<String>,
    /// "Title — Artist" at the moment you captured it, if something was playing.
    pub track: String,
}

const MAX_LEN: usize = 500;

/// Trim, collapse whitespace and cap the length. Empty input stays empty.
pub fn clean(text: &str) -> String {
    let s = text.split_whitespace().collect::<Vec<_>>().join(" ");
    s.chars().take(MAX_LEN).collect()
}

/// `#idea`, `#next` and friends, lowercased and de-duplicated. A note that ends
/// with a question mark also gets `question`.
pub fn parse_tags(text: &str) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        if let Some(t) = word.strip_prefix('#') {
            let t: String = t.chars().take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '-').collect();
            let t = t.to_lowercase();
            if !t.is_empty() && !tags.contains(&t) {
                tags.push(t);
            }
        }
    }
    if text.trim_end().ends_with('?') && !tags.iter().any(|t| t == "question") {
        tags.push("question".to_string());
    }
    tags
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_found_lowercased_and_unique() {
        assert_eq!(parse_tags("ship the popup #Next #idea #next"), vec!["next", "idea"]);
        assert_eq!(parse_tags("trailing #idea, punctuation"), vec!["idea"]);
        assert!(parse_tags("no tags here").is_empty());
        assert_eq!(parse_tags("# alone"), Vec::<String>::new());
    }

    #[test]
    fn questions_are_tagged() {
        assert_eq!(parse_tags("why is the blur costly?"), vec!["question"]);
        assert_eq!(parse_tags("is it #idea?"), vec!["idea", "question"]);
    }

    #[test]
    fn clean_collapses_and_caps() {
        assert_eq!(clean("  a   b\n c "), "a b c");
        assert_eq!(clean(&"x".repeat(900)).len(), 500);
        assert_eq!(clean("   "), "");
    }
}
