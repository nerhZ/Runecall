//! Sanitised Markdown parsing for note previews and the zoom reader.
//!
//! `pulldown-cmark` parses CommonMark/GFM into a small display model that the view layer maps to
//! plain Rune elements and text spans. Raw HTML is never interpreted, images never load remote
//! content, and only `http`, `https`, and `mailto` links stay clickable.

use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inline {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strikethrough: bool,
    pub code: bool,
    pub link: Option<String>,
    pub muted: bool,
}

impl Inline {
    fn matches_style(&self, other: &Self) -> bool {
        self.bold == other.bold
            && self.italic == other.italic
            && self.strikethrough == other.strikethrough
            && self.code == other.code
            && self.link == other.link
            && self.muted == other.muted
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Heading {
        level: u8,
        inlines: Vec<Inline>,
    },
    Paragraph {
        inlines: Vec<Inline>,
    },
    ListItem {
        marker: String,
        depth: usize,
        checked: Option<bool>,
        inlines: Vec<Inline>,
    },
    Quote {
        blocks: Vec<Block>,
    },
    Code {
        lang: Option<String>,
        text: String,
    },
    Rule,
    Table {
        header: Vec<Vec<Inline>>,
        rows: Vec<Vec<Vec<Inline>>>,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MarkdownDoc {
    pub blocks: Vec<Block>,
}

impl MarkdownDoc {
    pub fn plain_text(&self) -> String {
        let mut out = String::new();
        append_blocks_plain(&self.blocks, &mut out);
        out.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

pub fn parse(source: &str) -> MarkdownDoc {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);
    let parser = Parser::new_ext(source, options);
    let mut state = ParseState::new();
    for event in parser {
        state.event(event);
    }
    state.finish()
}

/// One-line plain text preview derived from Markdown without loading remote content.
pub fn plain_text_excerpt(source: &str, max_chars: usize) -> String {
    let doc = parse(source);
    let text = doc.plain_text();
    let count = text.chars().count();
    if count <= max_chars {
        return text;
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

struct ListState {
    ordered: bool,
    next: u64,
}

struct ItemState {
    marker: String,
    depth: usize,
    checked: Option<bool>,
    inlines: Vec<Inline>,
}

#[derive(Default)]
struct TableState {
    in_head: bool,
    current_row: Vec<Vec<Inline>>,
    current_cell: Vec<Inline>,
    heading: Vec<Vec<Inline>>,
    rows: Vec<Vec<Vec<Inline>>>,
}

#[derive(Default)]
struct ParseState {
    frames: Vec<Vec<Block>>,
    inlines: Vec<Inline>,
    heading_level: Option<u8>,
    bold: usize,
    italic: usize,
    strikethrough: usize,
    links: Vec<Option<String>>,
    image_depth: usize,
    image_alt: Vec<String>,
    lists: Vec<ListState>,
    items: Vec<ItemState>,
    code_block: Option<(Option<String>, String)>,
    in_html_block: bool,
    table: Option<TableState>,
}

impl ParseState {
    fn new() -> Self {
        Self {
            frames: vec![Vec::new()],
            ..Self::default()
        }
    }

    fn current_blocks(&mut self) -> &mut Vec<Block> {
        self.frames.last_mut().expect("markdown frame")
    }

    fn current_link(&self) -> Option<String> {
        self.links.iter().rev().find_map(|link| link.clone())
    }

    fn push_inline(&mut self, mut inline: Inline) {
        if self.image_depth > 0 {
            if let Some(alt) = self.image_alt.last_mut() {
                alt.push_str(&inline.text);
            }
            return;
        }
        if inline.link.is_none() {
            inline.link = self.current_link();
        }
        if let Some(table) = &mut self.table {
            push_table_inline(&mut table.current_cell, inline);
            return;
        }
        if self
            .inlines
            .last()
            .is_some_and(|last| last.matches_style(&inline))
        {
            let last = self.inlines.last_mut().expect("checked last inline");
            last.text.push_str(&inline.text);
        } else {
            self.inlines.push(inline);
        }
    }

    fn push_text(&mut self, text: &str, code: bool, muted: bool) {
        let text = if code {
            sanitize_code_text(text)
        } else {
            sanitize_inline_text(text)
        };
        if text.is_empty() {
            return;
        }
        let inline = Inline {
            text,
            bold: self.bold > 0,
            italic: self.italic > 0,
            strikethrough: self.strikethrough > 0,
            code,
            link: None,
            muted,
        };
        self.push_inline(inline);
    }

    fn flush_paragraph(&mut self) {
        let heading = self.heading_level.take();
        let inlines = std::mem::take(&mut self.inlines);
        if inlines.is_empty() {
            return;
        }
        if let Some(level) = heading {
            self.current_blocks()
                .push(Block::Heading { level, inlines });
        } else if let Some(item) = self.items.last_mut() {
            item.inlines.extend(inlines);
        } else {
            self.current_blocks().push(Block::Paragraph { inlines });
        }
    }

    fn finish_item(&mut self) {
        let Some(item) = self.items.pop() else {
            return;
        };
        let mut inlines = item.inlines;
        inlines.extend(std::mem::take(&mut self.inlines));
        if !inlines.is_empty() || item.checked.is_some() {
            self.current_blocks().push(Block::ListItem {
                marker: item.marker,
                depth: item.depth,
                checked: item.checked,
                inlines,
            });
        }
    }

    fn event(&mut self, event: Event<'_>) {
        match event {
            Event::Start(tag) => self.start_tag(tag),
            Event::End(tag) => self.end_tag(tag),
            Event::Text(text) => {
                if let Some((_, code)) = &mut self.code_block {
                    code.push_str(&sanitize_code_text(&text));
                    return;
                }
                let muted = self.in_html_block;
                self.push_text(&text, false, muted);
            }
            Event::Code(code) => self.push_text(&code, true, false),
            Event::InlineMath(math) | Event::DisplayMath(math) => {
                self.push_text(&format!("${math}$"), true, false);
            }
            Event::Html(html) | Event::InlineHtml(html) => {
                self.push_text(&html, false, true);
            }
            Event::FootnoteReference(label) => {
                self.push_text(&format!("[{label}]"), false, true);
            }
            Event::SoftBreak => {
                if self.code_block.is_none() && self.table.is_none() {
                    self.push_text(" ", false, false);
                }
            }
            Event::HardBreak => {
                if self.code_block.is_none() && self.table.is_none() {
                    self.push_text("\n", false, false);
                }
            }
            Event::Rule => {
                self.flush_paragraph();
                self.current_blocks().push(Block::Rule);
            }
            Event::TaskListMarker(checked) => {
                if let Some(item) = self.items.last_mut() {
                    item.checked = Some(checked);
                }
            }
        }
    }

    fn start_tag(&mut self, tag: Tag<'_>) {
        match tag {
            Tag::Paragraph => {}
            Tag::Heading { level, .. } => {
                self.flush_paragraph();
                self.heading_level = Some(heading_level_number(level));
            }
            Tag::BlockQuote(_) => {
                self.flush_paragraph();
                self.frames.push(Vec::new());
            }
            Tag::CodeBlock(kind) => {
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => info
                        .split_whitespace()
                        .next()
                        .filter(|word| !word.is_empty())
                        .map(sanitize_code_text),
                    CodeBlockKind::Indented => None,
                };
                self.code_block = Some((lang, String::new()));
            }
            Tag::HtmlBlock => {
                self.flush_paragraph();
                self.in_html_block = true;
            }
            Tag::List(start) => {
                self.flush_paragraph();
                self.lists.push(ListState {
                    ordered: start.is_some(),
                    next: start.unwrap_or(1),
                });
            }
            Tag::Item => {
                self.flush_paragraph();
                if !self.items.is_empty() {
                    // Flatten nested lists in document order: the parent item is complete
                    // before its children begin.
                    self.finish_item();
                }
                let depth = self.lists.len().saturating_sub(1);
                let marker = match self.lists.last_mut() {
                    Some(list) if list.ordered => {
                        let marker = format!("{}.", list.next);
                        list.next = list.next.saturating_add(1);
                        marker
                    }
                    _ => "•".to_owned(),
                };
                self.items.push(ItemState {
                    marker,
                    depth,
                    checked: None,
                    inlines: Vec::new(),
                });
                self.inlines.clear();
            }
            Tag::Table(_) => {
                self.flush_paragraph();
                self.table = Some(TableState::default());
            }
            Tag::TableHead => {
                if let Some(table) = &mut self.table {
                    table.in_head = true;
                }
            }
            Tag::TableRow => {
                if let Some(table) = &mut self.table {
                    table.current_row.clear();
                }
            }
            Tag::TableCell => {
                if let Some(table) = &mut self.table {
                    table.current_cell.clear();
                }
            }
            Tag::Emphasis => self.italic += 1,
            Tag::Strong => self.bold += 1,
            Tag::Strikethrough => self.strikethrough += 1,
            Tag::Link { dest_url, .. } => {
                self.links.push(safe_url(&dest_url));
            }
            Tag::Image { .. } => {
                self.image_depth += 1;
                self.image_alt.push(String::new());
            }
            _ => {}
        }
    }

    fn end_tag(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph => self.flush_paragraph(),
            TagEnd::Heading(_) => self.flush_paragraph(),
            TagEnd::BlockQuote(_) => {
                self.flush_paragraph();
                if self.frames.len() > 1 {
                    let blocks = self.frames.pop().unwrap_or_default();
                    self.current_blocks().push(Block::Quote { blocks });
                }
            }
            TagEnd::CodeBlock => {
                if let Some((lang, text)) = self.code_block.take() {
                    let text = text.trim_end_matches('\n').to_owned();
                    self.current_blocks().push(Block::Code { lang, text });
                }
            }
            TagEnd::HtmlBlock => {
                self.in_html_block = false;
                self.flush_paragraph();
            }
            TagEnd::List(_) => {
                self.flush_paragraph();
                self.lists.pop();
            }
            TagEnd::Item => self.finish_item(),
            TagEnd::Table => {
                if let Some(mut table) = self.table.take() {
                    let header = std::mem::take(&mut table.heading);
                    self.current_blocks().push(Block::Table {
                        header,
                        rows: table.rows,
                    });
                }
            }
            TagEnd::TableHead => {
                if let Some(table) = &mut self.table {
                    table.in_head = false;
                    table.heading = std::mem::take(&mut table.current_row);
                }
            }
            TagEnd::TableRow => {
                if let Some(table) = &mut self.table {
                    let row = std::mem::take(&mut table.current_row);
                    if table.in_head {
                        table.heading = row;
                    } else {
                        table.rows.push(row);
                    }
                }
            }
            TagEnd::TableCell => {
                if let Some(table) = &mut self.table {
                    let cell = std::mem::take(&mut table.current_cell);
                    table.current_row.push(cell);
                }
            }
            TagEnd::Emphasis => self.italic = self.italic.saturating_sub(1),
            TagEnd::Strong => self.bold = self.bold.saturating_sub(1),
            TagEnd::Strikethrough => self.strikethrough = self.strikethrough.saturating_sub(1),
            TagEnd::Link => {
                self.links.pop();
            }
            TagEnd::Image => {
                self.image_depth = self.image_depth.saturating_sub(1);
                let alt = self.image_alt.pop().unwrap_or_default();
                let alt = alt.trim();
                let label = if alt.is_empty() {
                    "[image]".to_owned()
                } else {
                    format!("[image: {alt}]")
                };
                self.push_inline(Inline {
                    text: label,
                    bold: false,
                    italic: false,
                    strikethrough: false,
                    code: false,
                    link: None,
                    muted: true,
                });
            }
            _ => {}
        }
    }

    fn finish(mut self) -> MarkdownDoc {
        if let Some((lang, text)) = self.code_block.take() {
            self.current_blocks().push(Block::Code {
                lang,
                text: text.trim_end_matches('\n').to_owned(),
            });
        }
        while self.frames.len() > 1 {
            self.flush_paragraph();
            let blocks = self.frames.pop().unwrap_or_default();
            self.current_blocks().push(Block::Quote { blocks });
        }
        self.flush_paragraph();
        let blocks = self.frames.pop().unwrap_or_default();
        MarkdownDoc { blocks }
    }
}

fn heading_level_number(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

fn push_table_inline(cell: &mut Vec<Inline>, inline: Inline) {
    if cell.last().is_some_and(|last| last.matches_style(&inline)) {
        cell.last_mut()
            .expect("checked cell inline")
            .text
            .push_str(&inline.text);
    } else {
        cell.push(inline);
    }
}

fn sanitize_inline_text(text: &str) -> String {
    text.chars()
        .filter(|ch| *ch == '\n' || *ch == '\t' || !ch.is_control())
        .collect::<String>()
        .replace('\r', "")
}

fn sanitize_code_text(text: &str) -> String {
    text.chars()
        .filter(|ch| *ch == '\n' || *ch == '\t' || !ch.is_control())
        .collect::<String>()
        .replace('\r', "")
}

pub fn safe_link_url(raw: &str) -> Option<String> {
    safe_url(raw)
}

fn safe_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parsed = url::Url::parse(trimmed).ok()?;
    match parsed.scheme().to_ascii_lowercase().as_str() {
        "http" | "https" | "mailto" => Some(trimmed.to_owned()),
        _ => None,
    }
}

fn append_blocks_plain(blocks: &[Block], out: &mut String) {
    for block in blocks {
        match block {
            Block::Heading { inlines, .. } | Block::Paragraph { inlines } => {
                append_inlines_plain(inlines, out);
                out.push(' ');
            }
            Block::ListItem { inlines, .. } => {
                append_inlines_plain(inlines, out);
                out.push(' ');
            }
            Block::Quote { blocks } => append_blocks_plain(blocks, out),
            Block::Code { text, .. } => {
                out.push_str(text);
                out.push(' ');
            }
            Block::Rule => {}
            Block::Table { header, rows } => {
                for cell in header {
                    append_inlines_plain(cell, out);
                    out.push(' ');
                }
                for row in rows {
                    for cell in row {
                        append_inlines_plain(cell, out);
                        out.push(' ');
                    }
                }
            }
        }
    }
}

fn append_inlines_plain(inlines: &[Inline], out: &mut String) {
    for inline in inlines {
        out.push_str(&inline.text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inlines_text(inlines: &[Inline]) -> String {
        inlines.iter().map(|inline| inline.text.as_str()).collect()
    }

    #[test]
    fn renders_headings_paragraphs_lists_and_inline_style() {
        let doc = parse(
            "# Title\n\nHello **bold** and *italic* with `code` and ~~gone~~.\n\n- [x] done\n- [ ] todo\n\n1. one\n2. two\n",
        );
        assert!(matches!(
            &doc.blocks[0],
            Block::Heading { level: 1, inlines } if inlines_text(inlines) == "Title"
        ));
        let Block::Paragraph { inlines } = &doc.blocks[1] else {
            panic!("expected paragraph");
        };
        assert_eq!(
            inlines_text(inlines),
            "Hello bold and italic with code and gone."
        );
        assert!(inlines.iter().any(|i| i.text.contains("bold") && i.bold));
        assert!(
            inlines
                .iter()
                .any(|i| i.text.contains("italic") && i.italic)
        );
        assert!(inlines.iter().any(|i| i.text.contains("code") && i.code));
        assert!(
            inlines
                .iter()
                .any(|i| i.text.contains("gone") && i.strikethrough)
        );
        assert!(matches!(
            &doc.blocks[2],
            Block::ListItem { checked: Some(true), marker, .. } if marker == "•"
        ));
        assert!(matches!(
            &doc.blocks[3],
            Block::ListItem {
                checked: Some(false),
                ..
            }
        ));
        assert!(matches!(
            &doc.blocks[4],
            Block::ListItem { marker, depth: 0, .. } if marker == "1."
        ));
        assert!(matches!(
            &doc.blocks[5],
            Block::ListItem { marker, .. } if marker == "2."
        ));
    }

    #[test]
    fn renders_quotes_code_blocks_rules_and_tables() {
        let doc = parse(
            "> quoted **text**\n\n```rust\nfn main() {\n    println!(\"hi\");\n}\n```\n\n---\n\n| A | B |\n|---|---|\n| 1 | 2 |\n",
        );
        assert!(matches!(&doc.blocks[0], Block::Quote { blocks } if blocks.len() == 1));
        assert!(matches!(
            &doc.blocks[1],
            Block::Code { lang: Some(lang), text } if lang == "rust" && text.contains("fn main()")
        ));
        assert_eq!(doc.blocks[2], Block::Rule);
        let Block::Table { header, rows } = &doc.blocks[3] else {
            panic!("expected table");
        };
        assert_eq!(header.len(), 2);
        assert_eq!(inlines_text(&header[0]), "A");
        assert_eq!(inlines_text(&rows[0][1]), "2");
    }

    #[test]
    fn sanitizes_html_images_and_unsafe_links() {
        let doc = parse(
            "<script>alert(1)</script>\n\n<img src=x onerror=alert(1)>\n\n![alt text](https://example.com/a.png)\n\nsee [safe](https://example.com) [bad](javascript:alert(1)) [file](file:///C:/secret.txt)\n",
        );
        let text = doc.plain_text();
        assert!(text.contains("<script>alert(1)</script>"));
        assert!(text.contains("[image: alt text]"));
        assert!(!text.contains("https://example.com/a.png"));
        assert!(!text.contains("javascript:alert(1)"));
        assert!(!text.contains("file:///C:/secret.txt"));
        let mut links = Vec::new();
        fn collect(blocks: &[Block], links: &mut Vec<String>) {
            for block in blocks {
                match block {
                    Block::Paragraph { inlines }
                    | Block::Heading { inlines, .. }
                    | Block::ListItem { inlines, .. } => {
                        for inline in inlines {
                            if let Some(link) = &inline.link {
                                links.push(link.clone());
                            }
                        }
                    }
                    Block::Quote { blocks } => collect(blocks, links),
                    Block::Table { header, rows } => {
                        for cell in header {
                            for inline in cell {
                                if let Some(link) = &inline.link {
                                    links.push(link.clone());
                                }
                            }
                        }
                        for row in rows {
                            for cell in row {
                                for inline in cell {
                                    if let Some(link) = &inline.link {
                                        links.push(link.clone());
                                    }
                                }
                            }
                        }
                    }
                    Block::Code { .. } | Block::Rule => {}
                }
            }
        }
        collect(&doc.blocks, &mut links);
        assert_eq!(links, vec!["https://example.com".to_owned()]);
        let text_links = doc
            .blocks
            .iter()
            .any(|block| matches!(block, Block::Paragraph { inlines } if inlines_text(inlines).contains("bad")));
        assert!(text_links);
    }

    #[test]
    fn renders_nested_lists_in_order_and_keeps_table_images_inside_cells() {
        let doc = parse("- parent\n  - child\n  - child 2\n- sibling\n");
        let items: Vec<(String, usize)> = doc
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::ListItem { depth, inlines, .. } => Some((inlines_text(inlines), *depth)),
                _ => None,
            })
            .collect();
        assert_eq!(
            items,
            vec![
                ("parent".to_owned(), 0),
                ("child".to_owned(), 1),
                ("child 2".to_owned(), 1),
                ("sibling".to_owned(), 0),
            ]
        );

        let doc = parse("| A |\n|---|\n| ![alt](x) |\n");
        let Block::Table { rows, .. } = &doc.blocks[0] else {
            panic!("expected table");
        };
        assert_eq!(inlines_text(&rows[0][0]), "[image: alt]");
        assert_eq!(doc.blocks.len(), 1, "no stray image paragraph after table");

        let doc = parse("#\n\nhello\n");
        assert!(matches!(
            &doc.blocks[0],
            Block::Paragraph { inlines } if inlines_text(inlines) == "hello"
        ));
    }

    #[test]
    fn handles_empty_malformed_unicode_and_plain_excerpt() {
        assert!(parse("").blocks.is_empty());
        assert!(!parse("***\n\n[broken").blocks.is_empty());
        let doc = parse("Café **日本** `x`");
        assert!(doc.plain_text().contains("Café 日本 x"));
        assert!(
            parse("![only alt]()")
                .plain_text()
                .contains("[image: only alt]")
        );
        assert_eq!(
            plain_text_excerpt("# Hi\n\n**there** world", 20),
            "Hi there world"
        );
        assert_eq!(plain_text_excerpt("abcdef", 4), "abc…");
    }
}
