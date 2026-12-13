//! A community's automod list (spec § 9, Automodération): one word or phrase
//! per line, matched by whole words, case ignored. Clients apply it.

/// `s` as ` word word … `: lowercase, letters and digits, one space between.
fn words(s: &str) -> String {
    let mut out = String::from(" ");
    for w in s
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        out.push_str(&w.to_lowercase());
        out.push(' ');
    }
    out
}

/// Whether a line of `list` is in `text`.
pub fn hits(list: &str, text: &str) -> bool {
    let text = words(text);
    list.lines()
        .map(words)
        .any(|line| line.len() > 1 && text.contains(&line))
}

#[cfg(test)]
mod tests {
    use super::hits;

    #[test]
    fn whole_words_and_phrases_case_ignored() {
        let list = "spam\nCroquettes au poisson\n!!!\n";
        assert!(hits(list, "Du SPAM, encore"));
        assert!(hits(list, "des croquettes-au-poisson ?"));
        assert!(!hits(list, "spammer"));
        assert!(!hits(list, "croquettes au thon"));
        assert!(!hits(list, "!!!"), "a line without letters matches nothing");
        assert!(!hits("", "spam"));
    }
}
