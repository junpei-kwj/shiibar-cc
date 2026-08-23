//! Session title lifted out of a Claude Code transcript (`transcript_path`
//! in the hook payload).
//!
//! The hook payload carries no title field of its own, so the transcript's
//! `custom-title` / `ai-title` records are the only source. Priority mirrors
//! the conversations index (`conversations::transcript`, M34): the last
//! `custom-title` wins over the last `ai-title`, both trimmed, empty treated
//! as absent.
//!
//! The index's third fallback — the head of the first user prompt — is
//! deliberately *not* reproduced here. It needs every `user` line parsed and
//! the active path walked, and the display side already degrades on its own
//! (title -> task -> last assistant reply), so `None` costs nothing.
//!
//! Cost matters: this runs on the hook path and transcripts reach tens of
//! megabytes, while title records are a handful of lines. Each line is
//! substring-screened before `serde_json` is allowed to touch it.

use serde_json::Value;

/// Screens for the two record types below. Matched with their surrounding
/// quotes so ordinary prose mentioning the words doesn't reach the parser.
const CUSTOM_TITLE_MARKER: &str = "\"custom-title\"";
const AI_TITLE_MARKER: &str = "\"ai-title\"";

/// Last `custom-title` -> last `ai-title` -> `None`.
///
/// Unparseable lines are skipped rather than failing the scan: a live
/// session's transcript has a half-written tail while the hook runs.
pub fn title_from_transcript(content: &str) -> Option<String> {
    let mut last_custom_title: Option<String> = None;
    let mut last_ai_title: Option<String> = None;

    for line in content.lines() {
        if !line.contains(CUSTOM_TITLE_MARKER) && !line.contains(AI_TITLE_MARKER) {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let Some(obj) = value.as_object() else {
            continue;
        };
        match obj.get("type").and_then(Value::as_str) {
            Some("custom-title") => {
                if let Some(t) = obj.get("customTitle").and_then(Value::as_str) {
                    last_custom_title = non_empty(t);
                }
            }
            Some("ai-title") => {
                if let Some(t) = obj.get("aiTitle").and_then(Value::as_str) {
                    last_ai_title = non_empty(t);
                }
            }
            _ => {}
        }
    }

    last_custom_title.or(last_ai_title)
}

fn non_empty(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(ls: &[&str]) -> String {
        ls.join("\n")
    }

    #[test]
    fn no_title_records_yields_none() {
        let content = lines(&[
            r#"{"type":"user","uuid":"u1","message":{"role":"user","content":"hello"}}"#,
            r#"{"type":"assistant","uuid":"a1"}"#,
        ]);
        assert_eq!(title_from_transcript(&content), None);
    }

    #[test]
    fn empty_input_yields_none() {
        assert_eq!(title_from_transcript(""), None);
    }

    #[test]
    fn takes_the_ai_title() {
        let content = r#"{"type":"ai-title","aiTitle":"shiibar-cc fork確認","sessionId":"s"}"#;
        assert_eq!(
            title_from_transcript(content).as_deref(),
            Some("shiibar-cc fork確認")
        );
    }

    /// The title is rewritten as the session goes on; the newest one wins.
    #[test]
    fn takes_the_last_ai_title() {
        let content = lines(&[
            r#"{"type":"ai-title","aiTitle":"first guess","sessionId":"s"}"#,
            r#"{"type":"user","uuid":"u1"}"#,
            r#"{"type":"ai-title","aiTitle":"second guess","sessionId":"s"}"#,
        ]);
        assert_eq!(
            title_from_transcript(&content).as_deref(),
            Some("second guess")
        );
    }

    /// Matches `conversations::transcript`: an owner-set title outranks the
    /// generated one even when the generated one is written later.
    #[test]
    fn prefers_custom_title_over_a_later_ai_title() {
        let content = lines(&[
            r#"{"type":"custom-title","customTitle":"Owner's title","sessionId":"s"}"#,
            r#"{"type":"ai-title","aiTitle":"AI given title","sessionId":"s"}"#,
        ]);
        assert_eq!(
            title_from_transcript(&content).as_deref(),
            Some("Owner's title")
        );
    }

    #[test]
    fn blank_and_whitespace_only_titles_are_absent() {
        let content = lines(&[
            r#"{"type":"ai-title","aiTitle":"real title","sessionId":"s"}"#,
            r#"{"type":"ai-title","aiTitle":"   ","sessionId":"s"}"#,
        ]);
        assert_eq!(title_from_transcript(&content), None);
    }

    #[test]
    fn titles_are_trimmed() {
        let content = r#"{"type":"ai-title","aiTitle":"  padded  ","sessionId":"s"}"#;
        assert_eq!(title_from_transcript(content).as_deref(), Some("padded"));
    }

    /// A live session's last line is half-written while the hook runs.
    #[test]
    fn a_truncated_tail_does_not_lose_earlier_titles() {
        let content = lines(&[
            r#"{"type":"ai-title","aiTitle":"kept","sessionId":"s"}"#,
            r#"{"type":"ai-title","aiTitle":"trunc"#,
        ]);
        assert_eq!(title_from_transcript(&content).as_deref(), Some("kept"));
    }

    /// The substring screen must not promote prose into a title.
    #[test]
    fn a_message_merely_mentioning_the_record_type_is_not_a_title() {
        let content = r#"{"type":"user","content":"what is \"ai-title\"?"}"#;
        assert_eq!(title_from_transcript(content), None);
    }

    /// A title record missing its payload key leaves the previous value in
    /// place rather than clearing it.
    #[test]
    fn a_title_record_without_its_field_is_ignored() {
        let content = lines(&[
            r#"{"type":"ai-title","aiTitle":"kept","sessionId":"s"}"#,
            r#"{"type":"ai-title","sessionId":"s"}"#,
        ]);
        assert_eq!(title_from_transcript(&content).as_deref(), Some("kept"));
    }
}
