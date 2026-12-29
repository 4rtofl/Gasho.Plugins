// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The references in the text of an issue or pull request that GitHub links: #17 after a space, a bracket or the start
//! (not inside a word or a URL, …/#17), another repository's owner/name#17 and owner/name@sha, and a commit's hash of 7
//! to 40 characters. A hash needs a digit and a letter, as GitHub links only the hashes of commits it has, and words
//! (defaced, acceded) and plain numbers are hex too.

/// What a reference names.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Named<'a> {
    Number(u32),
    Commit(&'a str),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ref<'a> {
    /// As the text has it.
    pub text: &'a str,
    /// Another repository's (owner/name); None: the item's own.
    pub repo: Option<&'a str>,
    pub named: Named<'a>,
}

/// JavaScript's `\w`.
fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// The first bytes of `text` that are all `is`.
fn run(text: &str, is: impl Fn(u8) -> bool) -> &str {
    let end = text.bytes().position(|b| !is(b)).unwrap_or(text.len());
    &text[..end]
}

/// The hash at the start of `text`, when it ends there.
fn hash(text: &str) -> Option<&str> {
    let hex = run(text, |b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    let ends = !text[hex.len()..].starts_with(|c: char| c.is_ascii() && (is_word(c as u8) || c == '-'));
    ((7..=40).contains(&hex.len()) && ends).then_some(hex)
}

/// The number after the # at the start of `text`.
fn number(text: &str) -> Option<&str> {
    let digits = run(text.strip_prefix('#')?, |b| b.is_ascii_digit());
    let after = text.as_bytes().get(digits.len() + 1);
    ((1..=9).contains(&digits.len()) && !after.is_some_and(|b| is_word(*b))).then_some(digits)
}

/// The length of owner/name at the start of `text`. The login of someone of Enterprise Managed Users has an underscore
/// (mona-cat_octo).
fn repo(text: &str) -> Option<usize> {
    let owner = run(text, |b| is_word(b) || b == b'-');
    let name = run(text[owner.len()..].strip_prefix('/')?, |b| {
        is_word(b) || matches!(b, b'.' | b'-')
    });
    let starts = owner.starts_with(|c: char| c.is_ascii_alphanumeric());
    (starts && owner.len() <= 39 && (1..=100).contains(&name.len())).then(|| owner.len() + 1 + name.len())
}

/// The reference that starts at the byte `at` of `text`.
pub fn ref_at(text: &str, at: usize) -> Option<Ref<'_>> {
    let before = at.checked_sub(1).map(|b| text.as_bytes()[b]);
    if before.is_some_and(|b| is_word(b) || b"/&#@.-".contains(&b)) {
        return None;
    }
    let rest = &text[at..];
    let of = repo(rest);
    let after = &rest[of.unwrap_or(0)..];
    let own = of.map(|len| &rest[..len]);
    let whole = |more: usize| &rest[..of.unwrap_or(0) + more];
    if let Some(digits) = number(after) {
        let number = digits.parse().ok().filter(|n| *n >= 1)?;
        return Some(Ref {
            text: whole(1 + digits.len()),
            repo: own,
            named: Named::Number(number),
        });
    }
    if own.is_some()
        && let Some(sha) = after.strip_prefix('@').and_then(hash)
    {
        return Some(Ref {
            text: whole(1 + sha.len()),
            repo: own,
            named: Named::Commit(sha),
        });
    }
    let sha = hash(rest)?;
    let is_commit = sha.bytes().any(|b| b.is_ascii_digit()) && sha.bytes().any(|b| b.is_ascii_lowercase());
    is_commit.then_some(Ref {
        text: sha,
        repo: None,
        named: Named::Commit(sha),
    })
}

/// `markdown` with `replace` in place of each reference that shows as text: not in code, in a link or an image, in a URL
/// or in HTML's own tags. `replace` gives None to leave one as it is.
pub fn replace_refs<'a>(markdown: &'a str, mut replace: impl FnMut(Ref<'a>) -> Option<String>) -> String {
    let mut out = String::with_capacity(markdown.len());
    for block in blocks(markdown) {
        match block {
            Block::Code(code) => out.push_str(code),
            Block::Prose(text) => prose(text, &mut out, &mut replace),
        }
    }
    out
}

enum Block<'a> {
    /// Fenced or indented.
    Code(&'a str),
    /// Up to a blank line: what is in line (a code span, a link) does not go past one.
    Prose(&'a str),
}

/// The mark that opens a fence, a backtick or a tilde, and how many of it.
fn fence(line: &str) -> Option<(u8, usize)> {
    let mark = *line.as_bytes().first().filter(|b| matches!(b, b'`' | b'~'))?;
    let len = run(line, |b| b == mark).len();
    (len >= 3 && !(mark == b'`' && line[len..].contains('`'))).then_some((mark, len))
}

fn is_list_item(line: &str) -> bool {
    let digits = run(line, |b| b.is_ascii_digit()).len();
    let marker = match digits {
        0 => line.starts_with(['-', '*', '+']),
        _ => digits <= 9 && line[digits..].starts_with(['.', ')']),
    };
    marker && line[digits + 1..].starts_with([' ', '\t', '\n'])
}

fn blocks(markdown: &str) -> Vec<Block<'_>> {
    let mut out = Vec::new();
    let (mut start, mut at) = (0, 0);
    let mut open: Option<(u8, usize)> = None;
    // An indented line is code after a blank line, but not in a list, where it goes on with the item.
    let (mut in_list, mut after_blank, mut in_code) = (false, true, false);
    let mut end = |from: &mut usize, to: usize, code: bool| {
        if to > *from {
            let text = &markdown[*from..to];
            out.push(if code { Block::Code(text) } else { Block::Prose(text) });
        }
        *from = to;
    };
    for line in markdown.split_inclusive('\n') {
        let (from, to) = (at, at + line.len());
        at = to;
        // A quote's and a list item's own fences start after their marks.
        let mut inner = line.trim_start_matches([' ', '\t', '>']);
        while is_list_item(inner) {
            inner = inner[inner.find([' ', '\t', '\n']).unwrap_or(0)..].trim_start_matches([' ', '\t']);
        }
        if let Some((mark, len)) = open {
            let marks = run(inner, |b| b == mark).len();
            if marks >= len && inner[marks..].trim().is_empty() {
                open = None;
                end(&mut start, to, true);
            }
            continue;
        }
        if let Some(opened) = fence(inner) {
            end(&mut start, from, in_code);
            (open, in_code, after_blank) = (Some(opened), false, false);
            continue;
        }
        if line.trim().is_empty() {
            if !in_code {
                end(&mut start, to, false);
            }
            after_blank = true;
            continue;
        }
        let indented = line.starts_with("    ") || line.starts_with('\t');
        let code = indented && !in_list && (after_blank || in_code);
        if code != in_code {
            end(&mut start, from, in_code);
            in_code = code;
        }
        if !line.starts_with([' ', '\t']) {
            in_list = is_list_item(line) || (in_list && !after_blank);
        }
        after_blank = false;
    }
    end(&mut start, at, open.is_some() || in_code);
    out
}

/// How far the end of a link or an element is looked for, in bytes: a text of nothing but "[" would take too long.
const FAR: usize = 4096;

/// The byte after the bracket that closes the one `text` starts with.
fn closing(text: &str, open: u8, close: u8) -> Option<usize> {
    let bytes = &text.as_bytes()[..text.len().min(FAR)];
    let (mut depth, mut i) = (0, 0);
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 1,
            b if b == open => depth += 1,
            b if b == close => {
                depth -= 1;
                if depth == 0 {
                    return Some(i + 1);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// The length of what starts `text` that has no references: code, a link, a tag, a URL, an escaped character.
fn passed_over(text: &str, starts_line: bool) -> Option<usize> {
    let bytes = text.as_bytes();
    match bytes[0] {
        b'\\' => Some(1 + usize::from(bytes.get(1).is_some_and(u8::is_ascii_punctuation))),
        b'`' => {
            let len = run(text, |b| b == b'`').len();
            let mut at = len;
            while let Some(next) = text[at..].find('`') {
                let marks = run(&text[at + next..], |b| b == b'`').len();
                at += next + marks;
                if marks == len {
                    return Some(at);
                }
            }
            Some(len)
        }
        b'[' => {
            let label = closing(text, b'[', b']')?;
            match bytes.get(label) {
                Some(b'(') => Some(label + closing(&text[label..], b'(', b')')?),
                Some(b'[') => Some(label + closing(&text[label..], b'[', b']')?),
                Some(b':') if starts_line => Some(text.find('\n').unwrap_or(text.len())),
                _ => None,
            }
        }
        b'<' => {
            if text.starts_with("<!--") {
                return Some(text.find("-->").map_or(text.len(), |end| end + 3));
            }
            let named = text[1..].trim_start_matches('/');
            let name = run(named, |b| b.is_ascii_alphanumeric());
            if !name.starts_with(|c: char| c.is_ascii_alphabetic()) {
                return None;
            }
            let end = text.find('>')? + 1;
            let is_whole = matches!(&*name.to_ascii_lowercase(), "a" | "code" | "pre") && bytes[1] != b'/';
            let closed = |open: &[u8]| open[..2] == *b"</" && open[2..].eq_ignore_ascii_case(name.as_bytes());
            let mut after = bytes[end..].windows(2 + name.len()).take(FAR);
            Some(end + after.position(closed).filter(|_| is_whole).unwrap_or(0))
        }
        b'h' | b'H' | b'w' | b'W' => {
            let starts = |with: &str| text.get(..with.len()).is_some_and(|t| t.eq_ignore_ascii_case(with));
            let is_url = ["https://", "http://", "www."].into_iter().any(starts);
            is_url.then(|| text.find(|c: char| c.is_whitespace() || c == '<').unwrap_or(text.len()))
        }
        _ => None,
    }
}

fn prose<'a>(text: &'a str, out: &mut String, replace: &mut impl FnMut(Ref<'a>) -> Option<String>) {
    let mut at = 0;
    while at < text.len() {
        // No reference, and nothing that has none, starts with Japanese.
        let plain = run(&text[at..], |b| !b.is_ascii());
        out.push_str(plain);
        at += plain.len();
        let rest = &text[at..];
        if rest.is_empty() {
            break;
        }
        let before = at.checked_sub(1).map(|b| text.as_bytes()[b]);
        // A URL starts where a word may: not in the middle of one.
        let may_start = !before.is_some_and(is_word) || !rest.starts_with(['h', 'H', 'w', 'W']);
        let starts_line = before.is_none_or(|b| b == b'\n');
        let passed = if may_start {
            passed_over(rest, starts_line)
        } else {
            None
        };
        if let Some(len) = passed {
            out.push_str(&rest[..len]);
            at += len;
            continue;
        }
        if let Some(found) = ref_at(text, at) {
            match replace(found) {
                Some(new) => out.push_str(&new),
                None => out.push_str(found.text),
            }
            at += found.text.len();
            continue;
        }
        out.push_str(&rest[..1]);
        at += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::{FAR, Named, Ref, ref_at, replace_refs};

    /// Each reference in `text`: its repository, and what it names.
    fn refs(text: &str) -> Vec<String> {
        let mut all = Vec::new();
        replace_refs(text, |r| {
            let repo = r.repo.unwrap_or("-");
            all.push(match r.named {
                Named::Number(n) => format!("{repo} {n}"),
                Named::Commit(sha) => format!("{repo} {sha}"),
            });
            None
        });
        all
    }

    /// `markdown` with each reference in brackets.
    fn marked(markdown: &str) -> String {
        replace_refs(markdown, |r| Some(format!("«{}»", r.text)))
    }

    #[test]
    fn a_number_is_found_as_github_links_it() {
        let text = "#19 の上に作る。(#35) と 4rtofl/Gasho#12 と https://x.example/#7、issue#8 と #9。";
        assert_eq!(refs(text), ["- 19", "- 35", "4rtofl/Gasho 12", "- 9"]);
        let first = Ref {
            text: "#19",
            repo: None,
            named: Named::Number(19),
        };
        assert_eq!(ref_at(text, 0), Some(first));
        assert_eq!(ref_at(text, text.find("の上").unwrap()), None);
    }

    #[test]
    fn another_repositorys_owner_may_be_a_login_with_an_underscore() {
        let text = "mona-cat_octo/app#17 と mona-cat_octo/app@2c37208 と _x/app#18";
        assert_eq!(refs(text), ["mona-cat_octo/app 17", "mona-cat_octo/app 2c37208"]);
    }

    #[test]
    fn digits_that_run_on_or_a_letter_right_after_are_no_number() {
        for text in ["#12abc", "#0 は無い", "#1234567890"] {
            assert!(refs(text).is_empty(), "{text}");
        }
    }

    #[test]
    fn a_commits_hash_is_found_and_words_and_numbers_in_hex_are_not() {
        let text = "64dda90 で直した。4rtofl/Gasho@2c37208、https://github.com/o/r/commit/abc1234 と defaced と 1234567 と @c0ffee1 と 123e4567-e89b。";
        assert_eq!(refs(text), ["- 64dda90", "4rtofl/Gasho 2c37208"]);
    }

    #[test]
    fn code_links_and_html_stay_as_they_are() {
        for text in [
            "`#5` と ``a ` #6`` と \\#7",
            "```\n#5\n```\n",
            "- 一つ\n  ~~~~\n  #5\n  ~~~\n  #6\n  ~~~~\n",
            "文\n\n    #5\n",
            "[#5](https://x.example/#6) と ![#7](a.png) と [a [#8] b](x) と [#9][a]",
            "[a]: https://x.example/ \"#5\"",
            "<img alt=\"#5\"> と <a href=\"x\">#6</a> と <!-- #7 -->",
            "https://github.com/o/r/issues/5#6 と www.x.example/#7",
        ] {
            assert_eq!(marked(text), text);
        }
    }

    #[test]
    fn the_text_around_them_has_its_references() {
        for (text, with) in [
            ("[#5] と <b>#6</b>", "[«#5»] と <b>«#6»</b>"),
            ("- 一つ\n\n    #5 は続き", "- 一つ\n\n    «#5» は続き"),
            ("```\n#5\n```\n#6", "```\n#5\n```\n«#6»"),
            ("閉じない ` と #5", "閉じない ` と «#5»"),
            ("一\n二 #5\r\n> #6", "一\n二 «#5»\r\n> «#6»"),
            ("👍#5 h#6 w #7", "👍«#5» h#6 w «#7»"),
        ] {
            assert_eq!(marked(text), with);
        }
    }

    #[test]
    fn a_text_of_brackets_that_never_close_takes_no_time() {
        let long = ["[", "<a>", "<a", "`[", "![x]("].map(|part| part.repeat(20_000 / part.len()));
        for text in long {
            assert_eq!(marked(&text), text);
        }
        let past = format!("[{}](x) #5", "あ".repeat(FAR));
        assert!(marked(&past).ends_with("«#5»"));
    }
}
