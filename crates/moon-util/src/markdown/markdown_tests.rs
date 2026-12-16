use super::MarkdownEscaped;

/// Catches `MarkdownEscaped` re-emitting a raw `<` or `>` after its HTML entity, or dropping the
/// plain text around one: the entity arms end the pending plain run (unlike the backslash arms,
/// which keep the escaped character in it), so a rewrite that restarts the run at the entity would
/// print `&lt;<` and one that skips the final flush would lose the text after the last entity.
///
/// Expected values follow the type's documented rule: `<` becomes `&lt;`, `>` becomes `&gt;`,
/// every other character in the input is copied unchanged.
#[test]
fn angle_brackets_become_entities_and_keep_the_text_around_them() {
    assert_eq!(MarkdownEscaped("a<b>c").to_string(), "a&lt;b&gt;c");
    assert_eq!(MarkdownEscaped("<>").to_string(), "&lt;&gt;");
    assert_eq!(MarkdownEscaped("x>").to_string(), "x&gt;");
    assert_eq!(MarkdownEscaped(">x").to_string(), "&gt;x");
    assert_eq!(
        MarkdownEscaped("ü<ß>é").to_string(),
        "ü&lt;ß&gt;é",
        "multi-byte neighbours are sliced on their char boundaries"
    );
}

/// Catches the backslash and entity arms losing track of each other's pending run: a `*` right
/// before `<` must still be printed (as `\*`) before the entity, and a `*` right after `>` must
/// still reach the output through the final flush.
///
/// Expected values by hand: `*` is a backslash-escaped character, so `*<` is `\*` then `&lt;`,
/// and `>*` is `&gt;` then `\*`.
#[test]
fn backslash_escapes_next_to_entities_keep_their_order() {
    assert_eq!(MarkdownEscaped("*<").to_string(), "\\*&lt;");
    assert_eq!(MarkdownEscaped(">*").to_string(), "&gt;\\*");
    assert_eq!(MarkdownEscaped("a*<b>*c").to_string(), "a\\*&lt;b&gt;\\*c");
}

/// Catches the final flush dropping a trailing plain run or inventing output for empty input.
#[test]
fn plain_and_empty_text_pass_through() {
    assert_eq!(MarkdownEscaped("").to_string(), "");
    assert_eq!(MarkdownEscaped("plain text").to_string(), "plain text");
}
