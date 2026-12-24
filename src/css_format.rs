//! Book CSS editor helpers like KOReader's Prettify and Condense buttons
//! (`readerstyletweak.lua` `onEditBookTweak`): one declaration per line, or
//! one rule per line. Comments, strings and nested `@media` blocks are kept.

#[derive(Debug, PartialEq)]
enum Item {
    Comment(String),
    /// A statement such as `@import url(x);`, without its `;`.
    Statement(String),
    Declaration(String),
    Rule {
        prelude: String,
        body: Vec<Item>,
    },
}

struct Parser<'a> {
    text: &'a [char],
    at: usize,
}

impl Parser<'_> {
    fn peek(&self, offset: usize) -> Option<char> {
        self.text.get(self.at + offset).copied()
    }

    fn skip_space(&mut self) {
        while self.peek(0).is_some_and(char::is_whitespace) {
            self.at += 1;
        }
    }

    fn comment(&mut self) -> String {
        let start = self.at;
        self.at += 2;
        while self.at < self.text.len() && !(self.peek(0) == Some('*') && self.peek(1) == Some('/'))
        {
            self.at += 1;
        }
        self.at = (self.at + 2).min(self.text.len());
        self.text[start..self.at].iter().collect()
    }

    /// Text up to (not including) the first of `stops` outside strings,
    /// brackets and comments; comments inside are kept.
    fn until(&mut self, stops: &[char]) -> String {
        let mut out = String::new();
        let mut depth = 0usize;
        while let Some(c) = self.peek(0) {
            if depth == 0 && stops.contains(&c) {
                break;
            }
            match c {
                '"' | '\'' => {
                    out.push(c);
                    self.at += 1;
                    while let Some(inner) = self.peek(0) {
                        out.push(inner);
                        self.at += 1;
                        if inner == '\\' {
                            if let Some(escaped) = self.peek(0) {
                                out.push(escaped);
                                self.at += 1;
                            }
                        } else if inner == c {
                            break;
                        }
                    }
                    continue;
                }
                '/' if self.peek(1) == Some('*') => {
                    out.push_str(&self.comment());
                    continue;
                }
                '(' | '[' => depth += 1,
                ')' | ']' => depth = depth.saturating_sub(1),
                _ => {}
            }
            out.push(c);
            self.at += 1;
        }
        out
    }

    /// The first of `;`, `{` or `}` ahead, outside strings and comments.
    fn next_stop(&self) -> Option<char> {
        let mut probe = Parser {
            text: self.text,
            at: self.at,
        };
        probe.until(&[';', '{', '}']);
        probe.peek(0)
    }

    fn items(&mut self, nested: bool) -> Vec<Item> {
        let mut items = Vec::new();
        loop {
            self.skip_space();
            match self.peek(0) {
                None => break,
                Some('}') if nested => {
                    self.at += 1;
                    break;
                }
                Some('}') => self.at += 1,
                Some('/') if self.peek(1) == Some('*') => items.push(Item::Comment(self.comment())),
                Some(_) => match self.next_stop() {
                    Some('{') => {
                        let prelude = self.until(&['{']);
                        self.at += 1;
                        let body = self.items(true);
                        items.push(Item::Rule {
                            prelude: squash(&prelude),
                            body,
                        });
                    }
                    _ => {
                        let text = squash(&self.until(&[';', '}']));
                        if self.peek(0) == Some(';') {
                            self.at += 1;
                        }
                        if text.is_empty() {
                            continue;
                        }
                        items.push(if nested {
                            Item::Declaration(text)
                        } else {
                            Item::Statement(text)
                        });
                    }
                },
            }
        }
        items
    }
}

/// Collapse runs of whitespace outside strings and comments.
fn squash(text: &str) -> String {
    let mut out = String::new();
    let mut space = false;
    let mut quote = None;
    let chars: Vec<char> = text.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        let c = chars[index];
        if let Some(open) = quote {
            out.push(c);
            if c == '\\' && index + 1 < chars.len() {
                index += 1;
                out.push(chars[index]);
            } else if c == open {
                quote = None;
            }
        } else if c == '"' || c == '\'' {
            if space && !out.is_empty() {
                out.push(' ');
            }
            space = false;
            quote = Some(c);
            out.push(c);
        } else if c == '/' && chars.get(index + 1) == Some(&'*') {
            if space && !out.is_empty() {
                out.push(' ');
            }
            space = false;
            let end = (index + 2..chars.len().saturating_sub(1))
                .find(|&i| chars[i] == '*' && chars[i + 1] == '/')
                .map_or(chars.len(), |i| i + 2);
            out.extend(&chars[index..end]);
            index = end;
            continue;
        } else if c.is_whitespace() {
            space = true;
        } else {
            if space && !out.is_empty() {
                out.push(' ');
            }
            space = false;
            out.push(c);
        }
        index += 1;
    }
    out
}

/// `name : value` becomes `name: value`.
fn declaration(text: &str) -> String {
    match text.split_once(':') {
        Some((name, value)) if !name.contains("/*") => {
            format!("{}: {}", name.trim(), value.trim())
        }
        _ => text.trim().to_owned(),
    }
}

/// Selectors split at top-level commas.
fn selectors(prelude: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut depth = 0usize;
    for c in prelude.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(current.trim().to_owned());
                current.clear();
                continue;
            }
            _ => {}
        }
        current.push(c);
    }
    parts.push(current.trim().to_owned());
    parts.retain(|part| !part.is_empty());
    parts
}

fn pretty(items: &[Item], indent: usize, out: &mut String) {
    let pad = "    ".repeat(indent);
    for (index, item) in items.iter().enumerate() {
        match item {
            Item::Comment(text) => {
                out.push_str(&pad);
                out.push_str(text);
                out.push('\n');
            }
            Item::Statement(text) => {
                out.push_str(&pad);
                out.push_str(text);
                out.push_str(";\n");
            }
            Item::Declaration(text) => {
                out.push_str(&pad);
                out.push_str(&declaration(text));
                out.push_str(";\n");
            }
            Item::Rule { prelude, body } => {
                let list = selectors(prelude);
                let header = if prelude.starts_with('@') {
                    prelude.clone()
                } else {
                    list.join(&format!(",\n{pad}"))
                };
                out.push_str(&pad);
                out.push_str(&header);
                out.push_str(" {\n");
                pretty(body, indent + 1, out);
                out.push_str(&pad);
                out.push_str("}\n");
                if indent == 0 && index + 1 < items.len() {
                    out.push('\n');
                }
            }
        }
    }
}

fn condensed(items: &[Item], out: &mut String) {
    for item in items {
        match item {
            Item::Comment(text) => {
                out.push_str(text);
                out.push(' ');
            }
            Item::Statement(text) => {
                out.push_str(text);
                out.push_str("; ");
            }
            Item::Declaration(text) => {
                out.push_str(&declaration(text));
                out.push_str("; ");
            }
            Item::Rule { prelude, body } => {
                let header = if prelude.starts_with('@') {
                    prelude.clone()
                } else {
                    selectors(prelude).join(", ")
                };
                out.push_str(&header);
                out.push_str(" { ");
                condensed(body, out);
                out.push_str("} ");
            }
        }
    }
}

/// KOReader's Prettify (`condensed = false`) and Condense (`true`).
pub(crate) fn prettify(css: &str, condense: bool) -> String {
    let chars: Vec<char> = css.chars().collect();
    let items = Parser {
        text: &chars,
        at: 0,
    }
    .items(false);
    let mut out = String::new();
    if condense {
        for item in &items {
            let mut line = String::new();
            condensed(std::slice::from_ref(item), &mut line);
            out.push_str(line.trim_end());
            out.push('\n');
        }
    } else {
        pretty(&items, 0, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::prettify;

    const MESSY: &str = "/* titles */ h1,h2 {text-indent:0;margin : 0 auto}p{font-family:\"A, B\", serif ;}\n@media (min-width: 10em) { p { color : black } }";

    #[test]
    fn prettify_puts_each_declaration_and_selector_on_its_own_line() {
        assert_eq!(
            prettify(MESSY, false),
            "/* titles */\nh1,\nh2 {\n    text-indent: 0;\n    margin: 0 auto;\n}\n\np {\n    font-family: \"A, B\", serif;\n}\n\n@media (min-width: 10em) {\n    p {\n        color: black;\n    }\n}\n"
        );
    }

    #[test]
    fn condense_keeps_one_rule_per_line_and_round_trips() {
        let condensed = prettify(MESSY, true);
        assert_eq!(
            condensed,
            "/* titles */\nh1, h2 { text-indent: 0; margin: 0 auto; }\np { font-family: \"A, B\", serif; }\n@media (min-width: 10em) { p { color: black; } }\n"
        );
        assert_eq!(prettify(&condensed, false), prettify(MESSY, false));
        assert_eq!(prettify("", false), "");
        assert_eq!(
            prettify("@import url(\"a;b.css\");", false),
            "@import url(\"a;b.css\");\n"
        );
    }
}
