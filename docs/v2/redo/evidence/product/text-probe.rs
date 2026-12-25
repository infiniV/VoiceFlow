#![allow(clippy::print_stdout, clippy::unwrap_used, reason = "probe")]
use vf_core::*;
fn main() {
    let cfg = Text::default();
    println!("== rules::apply with default settings");
    for s in [
        "The trial period ends on Friday.",
        "Add a colon after the key and a comma after the value.",
        "Remove the trailing comma in package.json.",
        "Split on the comma, then trim each part.",
        "Print a new line after each row.",
        "The new line item needs a price.",
        "Use a 5 mm drill bit.",
        "The ER was full.",
        "Scratch that itch with a small refactor.",
        "Refactor the parser. Fix the tests. No wait, scratch that. Only fix the tests.",
        "Run it on src slash main dot rs with dash dash verbose.",
        "Uh, I think, um, we should, you know, ship it.",
        "Add a question mark icon to the toolbar.",
    ] {
        println!("  {s}\n    -> {}", vf_text::rules::apply(s, &cfg).replace('\n', "\\n"));
    }
    println!("== one history edit, then the next dictation");
    for (pasted, fin, next) in [
        ("Put it over their.", "Put it over there.", "Their tests are failing."),
        ("I want to by it.", "I want to buy it.", "Sort by date and group by user."),
        ("Merge the to branches.", "Merge the two branches.", "I want to go to the store."),
        ("Check the right path.", "Check the write path.", "Is that the right answer?"),
        ("Update the red model.", "Update the read model.", "Make the button red."),
        ("The affect is small.", "The effect is small.", "Does this affect users?"),
        ("Use cloud code here.", "Use Claude Code here.", "Our cloud code runs on AWS."),
        ("Ask clawed about it.", "Ask Claude about it.", "The cat clawed the sofa."),
        ("Use the cloud model.", "Use the Claude model.", "Deploy to the cloud."),
        ("Fix the form.", "Fix the from.", "Submit the form."),
        ("Then we ship.", "Than we ship.", "Then run the tests."),
        ("Use tokyo for async.", "Use tokio for async.", "I am flying to Tokyo."),
        ("Open the superbase dashboard.", "Open the Supabase dashboard.", "Superbase is down."),
        ("Delete the cash.", "Delete the cache.", "Pay in cash."),
    ] {
        let ops = vf_text::learn::align(pasted, fin);
        let l = vf_text::learn::observe(&ops, &[], &[], EntrySource::HistoryEdit, true, "now");
        let mut rules = l.rules.clone();
        for (i, r) in rules.iter_mut().enumerate() { r.id = i as i64 + 1; }
        let (out, _) = vf_text::replace::apply(next, &rules, None, RulePhase::PostStt);
        println!("  edit [{pasted}] => [{fin}]  rules={}  next [{next}] -> [{out}]", rules.len());
    }
}
