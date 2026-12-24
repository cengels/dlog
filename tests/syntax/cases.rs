// Inputs in the format of `<activity>[:<project>] [+<tag>...]`, shared by the unit tests
// of the parser and the tests of the command line, which both include this file.

/// An input followed by the activity, project, and tags it must be parsed into.
type SyntaxCase = (&'static str, &'static str, &'static str, &'static [&'static str]);

const SYNTAX_CASES: &[SyntaxCase] = &[
    ("multi word activity:multi word project +multi word tag", "multi word activity", "multi word project", &["multi word tag"]),
    ("checking emails", "checking emails", "", &[]),
    ("coding:dlog +rust +tests", "coding", "dlog", &["rust", "tests"]),

    // Spaces around the separators
    ("a : b", "a", "b", &[]),
    ("a: b", "a", "b", &[]),
    ("a :b", "a", "b", &[]),
    ("coding + rust", "coding", "", &["rust"]),
    ("coding:dlog + rust + tests", "coding", "dlog", &["rust", "tests"]),
    ("multi word : other words + multi word tag + last", "multi word", "other words", &["multi word tag", "last"]),
    ("  coding   :   dlog   +   rust  ", "coding", "dlog", &["rust"]),

    // Empty parts
    ("activity:", "activity", "", &[]),
    ("activity: +tag", "activity", "", &["tag"]),
    ("activity +", "activity", "", &[]),
    ("activity:project +", "activity", "project", &[]),
    ("activity + +tag +", "activity", "", &["tag"]),

    // Only the first colon separates the project
    ("a:b:c", "a", "b:c", &[]),
    ("meeting:10:30 call +work", "meeting", "10:30 call", &["work"]),

    // A plus sign starts a tag only at the start of a word
    ("coding +c++", "coding", "", &["c++"]),
    ("c++ practice", "c++ practice", "", &[]),
    ("work+remote", "work+remote", "", &[]),
    ("c++:g++ flags +a+b c+d +e", "c++", "g++ flags", &["a+b c+d", "e"]),
    ("coding ++", "coding", "", &["+"]),

    // A colon after the start of the first tag belongs to the tag
    ("work +ticket:42", "work", "", &["ticket:42"]),
    ("a:b +c:d +e f", "a", "b", &["c:d", "e f"]),
    ("a:b:c +: +d:", "a", "b:c", &[":", "d:"]),

    // Tags keep their order and are not deduplicated
    ("a +z +a +z", "a", "", &["z", "a", "z"]),

    // Unicode and punctuation
    ("Frühstück:Müsli mit Äpfeln +süß", "Frühstück", "Müsli mit Äpfeln", &["süß"]),
    ("日本語:勉強 +漢字 +ひらがな", "日本語", "勉強", &["漢字", "ひらがな"]),
    ("🚀 launch:🌍 +🎉 party", "🚀 launch", "🌍", &["🎉 party"]),
    ("read, write & rest (part 1)!:it's a/b_c-d #2 +v1.2 +50%", "read, write & rest (part 1)!", "it's a/b_c-d #2", &["v1.2", "50%"]),
    ("2020:7 +007", "2020", "7", &["007"])
];

/// Inputs without an activity, which can be used as a filter but not to fill an entry.
const SYNTAX_CASES_WITHOUT_ACTIVITY: &[SyntaxCase] = &[
    ("", "", "", &[]),
    ("   ", "", "", &[]),
    (":", "", "", &[]),
    ("+", "", "", &[]),
    (":project", "", "project", &[]),
    ("+tag", "", "", &["tag"]),
    ("+ticket:42", "", "", &["ticket:42"]),
    (":multi word project +multi word tag +tag", "", "multi word project", &["multi word tag", "tag"])
];

/// Combines an activity, a project, and up to three tags, each with one and with several words.
fn syntax_combinations() -> Vec<(String, &'static str, &'static str, Vec<&'static str>)> {
    let all_tags: [&[&str]; 7] = [
        &[],
        &["rust"],
        &["multi word tag"],
        &["rust", "multi word tag"],
        &["multi word tag", "rust"],
        &["rust", "tests", "tag"],
        &["multi word tag", "second multi word tag", "tag of words"]
    ];
    let mut combinations = Vec::new();

    for activity in &["coding", "multi word activity"] {
        for project in &["", "dlog", "multi word project"] {
            for tags in &all_tags {
                let mut input = String::from(*activity);

                if !project.is_empty() {
                    input = format!("{}:{}", input, project);
                }

                for tag in *tags {
                    input = format!("{} +{}", input, tag);
                }

                combinations.push((input, *activity, *project, tags.to_vec()));
            }
        }
    }

    combinations
}
