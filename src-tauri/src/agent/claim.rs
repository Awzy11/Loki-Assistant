//! A reply that says something was changed when nothing was. Small local models do this ("I've updated your note") without
//! calling any tool. Checked in code: the model is asked once to do it or take it back, and if it still claims a change,
//! the reply is marked so the user isn't misled.

use regex::Regex;
use std::sync::OnceLock;

/// Sent to the model (not stored, not shown) after a reply that claims a change no tool made.
pub const NUDGE: &str = "[Loki check, not from the user] Your reply says something was changed, but no tool that changes anything \
succeeded in this turn, so nothing was written. If you already have everything the user needs you to write, make the change now \
with the tools and then report it. If you still need their answers or approval, ask for them and say that nothing has been \
written yet. Never invent answers for the user. If no change was meant, answer again without claiming one.";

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
        let done = "added|updated|saved|created|written|wrote|filled|logged|recorded|ticked|marked|moved|deleted|removed|appended|initiali[sz]ed|rewritten|archived|checked off|re-?ordered|rescheduled|scheduled|shifted|pushed|edited|corrected";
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
    re.is_match(&own.join("\n").replace("**", ""))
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
