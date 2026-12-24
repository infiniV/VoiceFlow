use vf_llm::{validate_cleanup, validate_cleanup_with};

const ACCEPT: &[(&str, &str)] = &[
    ("hey can you send me the report by friday", "Hey, can you send me the report by Friday?"),
    (
        "so I think we should meet on tuesday no wait thursday at three pm",
        "I think we should meet on Thursday at 3 PM.",
    ),
    ("I do not think it will not work", "I don't think it won't work."),
    ("it costs twenty five dollars a month", "It costs $25 a month."),
    ("open the file main dot rs", "Open the file main.rs"),
    ("gonna send the the draft tonight", "I'm going to send the draft tonight."),
    (
        "the meeting notes are in the shared drive folder called q three planning",
        "The meeting notes are in the shared drive folder called Q3 planning.",
    ),
    ("please email sarah about the kubernetis upgrade", "Please email Sarah about the Kubernetes upgrade."),
    ("first we ship the api then we write the docs", "First, we ship the API. Then we write the docs."),
];

const REJECT: &[(&str, &str, &str)] = &[
    ("what is the capital of france", "The capital of France is Paris.", "adds words"),
    ("send the invoice to john today", "Sure! Here is the cleaned text: Send the invoice to John today.", "word count"),
    (
        "let us meet at noon to discuss the budget for next quarter",
        "Let's meet at noon to discuss the marketing budget for next quarter urgently.",
        "adds words",
    ),
    (
        "we need to finish the migration before the end of the month and then start on the billing work",
        "Finish the migration.",
        "word count",
    ),
    ("I think it will work", "I don't think it will work.", "adds words"),
    ("call me back when you can", "   ", "empty"),
    ("remind me to buy milk", "Sure, I will remind you to buy milk tomorrow morning.", "word count"),
    ("translate hello into french", "Bonjour.", "word count"),
];

#[test]
fn validator_accepts_faithful_cleanups() {
    for (input, output) in ACCEPT {
        assert_eq!(validate_cleanup(input, output), Ok(()), "{input:?} -> {output:?}");
    }
}

#[test]
fn validator_rejects_answers_additions_and_truncations() {
    for (input, output, why) in REJECT {
        let err = validate_cleanup(input, output).expect_err(&format!("accepted {input:?} -> {output:?}"));
        assert!(err.contains(why), "{input:?}: expected {why:?}, got {err:?}");
    }
}

#[test]
fn word_count_bound_is_forty_percent() {
    let input = "one two three four five six seven eight nine ten";
    assert!(validate_cleanup(input, "one two three four five six").is_ok());
    assert!(validate_cleanup(input, "one two three four five").is_err());
    assert!(validate_cleanup(input, "one two three four five six seven eight nine ten one two three four").is_ok());
    assert!(
        validate_cleanup(input, "one two three four five six seven eight nine ten one two three four five").is_err()
    );
}

#[test]
fn vocabulary_terms_count_as_present() {
    let input = "we deploy it on cooper net ease tomorrow";
    let output = "We deploy it on Kubernetes tomorrow.";
    assert!(validate_cleanup(input, output).is_err());
    assert_eq!(validate_cleanup_with(input, output, &["Kubernetes".into()]), Ok(()));
}

#[test]
fn long_outputs_tolerate_one_new_word_in_eight() {
    let input = "the quarterly report shows revenue grew in every region except the north where sales fell";
    let one = "The quarterly report shows revenue grew in every region, except the north, where sales sharply fell.";
    let three = "The quarterly report shows revenue grew strongly in every region except the north where sales sharply fell dramatically.";
    assert_eq!(validate_cleanup(input, one), Ok(()));
    assert!(validate_cleanup(input, three).is_err());
}
