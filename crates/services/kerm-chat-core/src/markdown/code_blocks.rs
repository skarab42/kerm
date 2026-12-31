//! CommonMark-compliant fenced code block extraction for per-block copy workflows.

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

/// A single fenced code block extracted from a Markdown message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedCodeBlock {
    /// Primary language token from the opening fence info string (e.g. `"rust"` from `"rust,no_run"`).
    pub language: Option<String>,
    /// Verbatim code body with at most one trailing `\n` stripped.
    pub content: String,
    /// Number of lines in [`Self::content`] (`0` for an empty block, otherwise `content.lines().count()`).
    pub line_count: usize,
}

/// Extracts all fenced code blocks (```` ``` ```` and `~~~`, including inside blockquotes and
/// lists) in document order, ignoring indented code blocks.
#[must_use]
pub fn extract_fenced_code_blocks(markdown: &str) -> Vec<ExtractedCodeBlock> {
    let options =
        Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS;
    let parser = Parser::new_ext(markdown, options);
    let mut blocks = Vec::new();
    let mut current: Option<(Option<String>, String)> = None;

    for event in parser {
        match event {
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) => {
                current = Some((extract_language_token(&info), String::new()));
            }
            Event::Text(text) => {
                if let Some((_, ref mut content)) = current {
                    content.push_str(&text);
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some((language, mut content)) = current.take() {
                    if content.ends_with('\n') {
                        content.pop();
                    }
                    let line_count = if content.is_empty() {
                        0
                    } else {
                        content.lines().count()
                    };
                    blocks.push(ExtractedCodeBlock {
                        language,
                        content,
                        line_count,
                    });
                }
            }
            _ => {}
        }
    }

    blocks
}

fn extract_language_token(info: &str) -> Option<String> {
    info.trim()
        .split(|c: char| c.is_whitespace() || c == ',')
        .next()
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::{ExtractedCodeBlock, extract_fenced_code_blocks};

    #[test]
    fn extracts_backtick_and_tilde_fenced_blocks_and_ignores_indented() {
        let md = "\
Intro text

    indented_code_ignored();

```rust,no_run
fn main() {
    println!(\"hi\");
}
```

Between

~~~python title=\"app.py\"
print(1)
~~~

```
plain block
```
";
        let blocks = extract_fenced_code_blocks(md);
        assert_eq!(
            blocks,
            vec![
                ExtractedCodeBlock {
                    language: Some("rust".to_owned()),
                    content: "fn main() {\n    println!(\"hi\");\n}".to_owned(),
                    line_count: 3,
                },
                ExtractedCodeBlock {
                    language: Some("python".to_owned()),
                    content: "print(1)".to_owned(),
                    line_count: 1,
                },
                ExtractedCodeBlock {
                    language: None,
                    content: "plain block".to_owned(),
                    line_count: 1,
                },
            ]
        );
    }

    #[test]
    fn extracts_nested_blocks_inside_blockquotes_and_lists() {
        let md = "\
> ```sh
> echo quoted
> ```

- item
  ```json
  {\"ok\": true}
  ```
";
        let blocks = extract_fenced_code_blocks(md);
        assert_eq!(
            blocks,
            vec![
                ExtractedCodeBlock {
                    language: Some("sh".to_owned()),
                    content: "echo quoted".to_owned(),
                    line_count: 1,
                },
                ExtractedCodeBlock {
                    language: Some("json".to_owned()),
                    content: "{\"ok\": true}".to_owned(),
                    line_count: 1,
                },
            ]
        );
    }

    #[test]
    fn handles_empty_fenced_blocks_and_no_blocks() {
        assert_eq!(
            extract_fenced_code_blocks("plain text with `inline` code"),
            Vec::new()
        );
        assert_eq!(
            extract_fenced_code_blocks("```rust\n```"),
            vec![ExtractedCodeBlock {
                language: Some("rust".to_owned()),
                content: String::new(),
                line_count: 0,
            }]
        );
        // Single blank line inside a fenced block has one trailing newline stripped -> empty.
        assert_eq!(
            extract_fenced_code_blocks("```\n\n```"),
            vec![ExtractedCodeBlock {
                language: None,
                content: String::new(),
                line_count: 0,
            }]
        );
        // Two blank lines inside a fenced block -> one preserved newline, 1 line.
        assert_eq!(
            extract_fenced_code_blocks("```\n\n\n```"),
            vec![ExtractedCodeBlock {
                language: None,
                content: "\n".to_owned(),
                line_count: 1,
            }]
        );
    }
}
