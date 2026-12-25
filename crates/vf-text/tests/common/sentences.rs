//! Also read by vf-context, whose file names must leave ordinary speech alone too.

/// (said, wanted) with default settings. The first 13 come from the product review.
pub const SENTENCES: &[(&str, &str)] = &[
    ("The trial period ends on Friday.", "The trial period ends on Friday."),
    (
        "Add a colon after the key and a comma after the value.",
        "Add a colon after the key and a comma after the value.",
    ),
    ("Remove the trailing comma in package.json.", "Remove the trailing comma in package.json."),
    ("Split on the comma, then trim each part.", "Split on the comma, then trim each part."),
    ("Print a new line after each row.", "Print a new line after each row."),
    ("The new line item needs a price.", "The new line item needs a price."),
    ("Use a 5 mm drill bit.", "Use a 5 mm drill bit."),
    ("The ER was full.", "The ER was full."),
    ("Scratch that itch with a small refactor.", "Scratch that itch with a small refactor."),
    (
        "Refactor the parser. Fix the tests. No wait, scratch that. Only fix the tests.",
        "Refactor the parser. Fix the tests. No wait, scratch that. Only fix the tests.",
    ),
    (
        "Run it on src slash main dot rs with dash dash verbose.",
        "Run it on src slash main dot rs with dash dash verbose.",
    ),
    ("Uh, I think, um, we should, you know, ship it.", "I think, we should, you know, ship it."),
    ("Add a question mark icon to the toolbar.", "Add a question mark icon to the toolbar."),
    // Developer speech and other words the rules could take for a filler or for loose punctuation.
    ("Make the column a period instead of a semicolon.", "Make the column a period instead of a semicolon."),
    ("Escape the newline and the colon in the YAML key.", "Escape the newline and the colon in the YAML key."),
    ("Edit the .env file and the .github folder.", "Edit the .env file and the .github folder."),
    ("Port it to .NET and listen on :8080.", "Port it to .NET and listen on :8080."),
    ("Run cd .. and then git add . again.", "Run cd .. and then git add . again."),
    ("Mark the rule !important, then use ::before.", "Mark the rule !important, then use ::before."),
    ("The gap is 5 um wide.", "The gap is 5 um wide."),
    ("Train the HMM on the UM data set.", "Train the HMM on the UM data set."),
    ("The battery holds 100 Ah.", "The battery holds 100 Ah."),
    ("Uh oh, the build is red.", "Uh oh, the build is red."),
    ("Um, useState is wrong here.", "useState is wrong here."),
    ("So, uh, npm install fails, um.", "So, npm install fails."),
    ("I think um... we should wait.", "I think we should wait."),
    ("Umm, the er diagram is stale.", "The er diagram is stale."),
    ("He typed \"well uh\" and left.", "He typed \"well uh\" and left."),
];
