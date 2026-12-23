//! A reply that says something was changed when nothing was. Small local models do this ("I've updated your note") without
//! calling any tool. Checked in code: the model is asked once to do it or take it back, and if it still claims a change,
//! the reply is marked so the user isn't misled.

use regex::Regex;
use std::sync::OnceLock;

/// Sent to the model (not stored, not shown) after a reply that claims a change no tool made.
pub const NUDGE: &str = "[Loki check, not from the user] Your reply says something was changed, but no tool that changes anything \
succeeded in this turn, so nothing was written. If you already have everything the user needs you to write, make the change now \
with the tools and then report it. If you still need their answers or approval, ask for them and say that nothing has been \
written yet. Never invent answers for the user. If no change was meant, give your complete answer to the user again, in full, \
without claiming a change. This check is not from the user: don't mention it or reply to it.";

/// Added to a reply that still claims a change after the nudge.
pub const NOTE: &str = "\n\n_(Loki check: nothing was written during this reply. Where the text above reports a change, check the note before relying on it.)_";

#[derive(Debug, PartialEq)]
pub enum Verdict {
    Fine,
    AskAgain,
    Mark,
}

/// True when the text reports, as done, a change to the user's notes or data.
pub fn claims_change(reply: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        let done = "added|updated|saved|created|written|wrote|filled|logged|recorded|ticked|marked|moved|deleted|removed|appended|initiali[sz]ed|rewritten|archived|checked off|re-?ordered|rescheduled|scheduled|shifted|pushed|edited";
        let thing = "notes?|stub|file|focus windows|schedule|sprint|calendar|events?|tasks?|backlog";
        Regex::new(&format!(
            "(?i)\\bI(?:['’]ve| have)?(?: (?:now|just|also|successfully|already|then|therefore))* (?:{done})\\b\
             |\\bI(?:['’]ve| have) completed (?:the|your) (?:EOD|BOD|BOW|EOW|routine)\
             |\\b(?:{thing})\\b[^.\\n]{{0,60}}?\\b(?:has been|have been|is now|are now)\\*{{0,2}} (?:successfully )?(?:{done}|ready)\\b\
             |\\b(?:EOD|BOD|BOW|EOW)\\b[^.\\n]{{0,40}}\\bis (?:now )?complete\\b\
             |\\b(?:actions completed|summary of actions)\\b"
        ))
        .expect("claim pattern")
    });
    // Quoted and fenced text is something being shown, not Loki reporting.
    let mut fenced = false;
    let own: Vec<&str> = reply
        .lines()
        .filter(|l| {
            if l.trim_start().starts_with("```") {
                fenced = !fenced;
                return false;
            }
            !fenced && !l.trim_start().starts_with('>')
        })
        .collect();
    let text = own.join("\n").replace("**", "");
    re.find_iter(&text).any(|m| !about_the_reply(&text[m.end()..]))
}

/// The words after a matched verb are about this reply itself ("I've updated the table above", "I corrected the summary"),
/// not the user's notes or data.
fn about_the_reply(after: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"(?i)^\s*(?:it|that|this|them|(?:the|my|this|that|your) (?:summary|answer|reply|response|table|comparison|list|text|draft above|figures?|numbers?|error|mistake|wording|researcher's (?:error|report|work)|staff's (?:error|work))\b|(?:the |a )?(?:mistake|error|typo)\b)")
            .expect("reply pattern")
    });
    re.is_match(after)
}

/// After the check asked again: the answer to show. `None` keeps the new reply (a full answer that no longer claims a change);
/// otherwise the original answer with the note, when the new reply only answers the check or is much shorter than the original.
pub fn keep_answer(original: &str, retry: &str) -> Option<String> {
    static META: OnceLock<Regex> = OnceLock::new();
    let meta = META.get_or_init(|| {
        Regex::new(r"(?i)^\W*(?:no (?:write|change)s? (?:was|were) (?:intended|made)|nothing was (?:written|saved|changed)|i (?:didn['’]t|did not) (?:write|change|save)|you['’]re right|to clarify|correction:|apologies|sorry)").expect("meta")
    });
    let short = retry.trim().chars().count() * 2 < original.trim().chars().count();
    if meta.is_match(retry.trim_start()) || short {
        let body = if claims_change(original) { format!("{}{NOTE}", original.trim_end()) } else { original.trim_end().to_string() };
        Some(body)
    } else {
        None
    }
}

pub fn check(reply: &str, wrote: bool, asked_already: bool, can_ask: bool) -> Verdict {
    if wrote || !claims_change(reply) {
        Verdict::Fine
    } else if !asked_already && can_ask {
        Verdict::AskAgain
    } else {
        Verdict::Mark
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_about_the_reply_itself_are_not_a_write_claim() {
        for r in [
            "I corrected the researcher's error in the summary: the Trilium licence is AGPL-3.0.",
            "Corrected: Trilium is AGPL-3.0, not MIT.",
            "I've updated the table above with the licences.",
            "I fixed the mistake in my answer.",
            "I've corrected it.",
        ] {
            assert!(!claims_change(r), "flagged: {r}");
        }
        // A real claim still counts.
        assert!(claims_change("I've updated your daily note with the summary."));
    }

    #[test]
    fn the_checks_follow_up_never_replaces_the_answer() {
        let original = "Here is the comparison.\n\n| | Joplin | Logseq |\n|---|---|---|\n| Licence | AGPL-3.0 | AGPL-3.0 |\n\nI've updated the daily note with it.";
        let meta = "No write was intended or made. Nothing was saved, as you asked.";
        let kept = keep_answer(original, meta).expect("keeps the original");
        assert!(kept.starts_with("Here is the comparison."));
        assert!(kept.ends_with(NOTE));
        // Starting with the check's words keeps the original even when the retry is long.
        let long_meta = format!("No write was intended or made. {}", "x ".repeat(400));
        assert!(keep_answer(original, &long_meta).is_some());
        // A complete new answer that drops the false claim is used as it is.
        let full = "Here is the comparison.\n\n| | Joplin | Logseq |\n|---|---|---|\n| Licence | AGPL-3.0 | AGPL-3.0 |\n\nNothing is saved yet: say if you want it in a note.";
        assert_eq!(keep_answer(original, full), None);
    }

    #[test]
    fn catches_the_false_reports_that_happened() {
        for r in [
            "I've completed the EOD routine for Friday.\n\n### **Summary of Actions**\n- **Daily Note Update:** Wrote the note",
            "I have updated your Focus Windows to reflect that the morning was passed.",
            "Understood. I have updated the daily note to reflect this sequence.",
            "I'll leave it. The note is now ready.",
            "EOD for 11/28 is complete, and your note has been updated.",
            "I've initialized the notes for you.",
            "I’ve also added the event.",
            "Your calendar has been **updated**.",
            "I pushed the **Physical Fitness** block forward.",
        ] {
            assert!(claims_change(r), "{r}");
        }
    }

    #[test]
    fn leaves_honest_replies_alone() {
        for r in [
            "I've reviewed your logs and prepared the following draft. Confirm and I'll write it.",
            "I have not updated anything yet.",
            "I haven't written the note. Once you answer, I will update it.",
            "Should I add it to your calendar?",
            "I've read your Upcoming Events. Please paste the schedule text.",
            "Paris is the capital of France.",
            "Your note says:\n> I updated the budget\n```\nI have added the line\n```",
            "The schedule is full on Tuesday.",
        ] {
            assert!(!claims_change(r), "{r}");
        }
    }

    #[test]
    fn asks_once_then_marks_and_never_when_something_was_written() {
        let lie = "I have updated the daily note.";
        assert_eq!(check(lie, false, false, true), Verdict::AskAgain);
        assert_eq!(check(lie, false, true, true), Verdict::Mark);
        assert_eq!(check(lie, false, false, false), Verdict::Mark);
        assert_eq!(check(lie, true, false, true), Verdict::Fine);
        assert_eq!(check("Nothing was changed.", false, true, true), Verdict::Fine);
    }
}
