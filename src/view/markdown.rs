use super::*;

fn markdown_inline_el(
    inlines: &[crate::markdown::Inline],
    size: f32,
    weight: f32,
    line_height: f32,
    base_color: Color,
) -> El {
    let mut content = String::new();
    let mut spans: Vec<Span> = Vec::new();
    let mut links: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    let mut strikes: Vec<(usize, usize, Option<Color>)> = Vec::new();
    for inline in inlines {
        let start = content.len();
        content.push_str(&inline.text);
        let end = content.len();
        if start == end {
            continue;
        }
        let mut span = Span::new(start, end);
        let mut styled = false;
        if inline.bold {
            span.weight = Some((weight + 130.0).min(760.0));
            styled = true;
        }
        if inline.italic {
            span = span.italic();
            styled = true;
        }
        if inline.code {
            span = span.mono().bg(theme::veil(0.075), 2.5).color(theme::ink());
            styled = true;
        }
        if inline.muted {
            span = span.color(theme::faint());
            styled = true;
        }
        if let Some(url) = &inline.link {
            span = span
                .color(theme::accent_soft())
                .underline(theme::accent_soft());
            links.push((start..end, url.clone()));
            styled = true;
        }
        if inline.strikethrough {
            strikes.push((start, end, Some(theme::faint())));
        }
        if styled {
            spans.push(span);
        }
    }
    let mut el = text(content)
        .font(theme::style(size, weight).lh(line_height))
        .color(base_color)
        .wrap();
    if !spans.is_empty() {
        el = el.spans(spans);
    }
    if !strikes.is_empty() {
        el = el.strikes(strikes);
    }
    for (range, url) in links {
        el = el.link(Link::new(range, url));
    }
    el.on_link(|s: &mut AppState, url: &str, tx: &mut Tx| s.open_markdown_link(url, tx))
}

fn markdown_blocks_el(blocks: &[crate::markdown::Block], indent: f32, muted: bool) -> El {
    let mut body = col().w_full().gap(7.0).pl(indent);
    for block in blocks {
        body = body.child(markdown_block_el(block, muted));
    }
    body
}

fn markdown_block_el(block: &crate::markdown::Block, muted: bool) -> El {
    use crate::markdown::Block;
    let base_color = if muted { theme::muted() } else { theme::ink() };
    match block {
        Block::Heading { level, inlines } => {
            let (size, weight, lh) = match level {
                1 => (20.0, 720.0, 26.0),
                2 => (17.0, 680.0, 23.0),
                3 => (14.5, 650.0, 20.0),
                _ => (12.8, 640.0, 18.5),
            };
            markdown_inline_el(inlines, size, weight, lh, base_color)
        }
        Block::Paragraph { inlines } => markdown_inline_el(inlines, 12.5, 470.0, 19.0, base_color),
        Block::ListItem {
            marker,
            depth,
            checked,
            inlines,
        } => {
            let marker_text = match checked {
                Some(true) => "☑".to_owned(),
                Some(false) => "☐".to_owned(),
                None => marker.clone(),
            };
            let marker_color = if checked.is_some() {
                theme::green_soft()
            } else {
                theme::accent_soft()
            };
            row()
                .w_full()
                .gap(8.0)
                .pl(12.0 * *depth as f32)
                .child(
                    el().w(18.0).shrink_by(0.0).child(
                        text(marker_text)
                            .font(theme::style(11.0, 650.0))
                            .color(marker_color),
                    ),
                )
                .child(
                    markdown_inline_el(inlines, 12.5, 470.0, 19.0, base_color)
                        .grow(1.0)
                        .min_w(0.0),
                )
        }
        Block::Quote { blocks } => row()
            .w_full()
            .gap(8.0)
            .pl(6.0)
            .child(
                el().w(2.0)
                    .shrink_by(0.0)
                    .fill(theme::alpha(theme::accent(), 0.48)),
            )
            .child(markdown_blocks_el(blocks, 8.0, true).grow(1.0).min_w(0.0)),
        Block::Code { lang, text: code } => {
            let mut box_col = col()
                .w_full()
                .gap(4.0)
                .padding(10.0)
                .radius(8.0)
                .fill(theme::inset_tint())
                .border(1.0, theme::border_faint());
            if let Some(lang) = lang {
                box_col = box_col.child(
                    text(lang.clone())
                        .font(theme::style(9.0, 650.0))
                        .color(theme::green_soft()),
                );
            }
            if !code.is_empty() {
                box_col = box_col.child(
                    text(code.clone())
                        .font(theme::style(11.5, 450.0).lh(17.0))
                        .color(theme::ink())
                        .wrap()
                        .span_family(0..code.len(), SpanFamily::Mono)
                        .mono_tab_columns(NonZeroU8::new(4).unwrap_or(NonZeroU8::MIN)),
                );
            }
            box_col
        }
        Block::Rule => el().w_full().h(1.0).fill(theme::border_faint()),
        Block::Table { header, rows } => {
            let mut table = col().w_full().gap(4.0);
            if !header.is_empty() {
                table = table.child(markdown_table_row(header, true, muted));
            }
            for row in rows {
                table = table.child(markdown_table_row(row, false, muted));
            }
            table
        }
    }
}

fn markdown_table_row(cells: &[Vec<crate::markdown::Inline>], header: bool, muted: bool) -> El {
    let mut row_el = row().w_full().gap(10.0).items_start();
    for cell in cells {
        let weight = if header { 640.0 } else { 470.0 };
        row_el = row_el.child(
            markdown_inline_el(
                cell,
                if header { 11.5 } else { 12.0 },
                weight,
                18.0,
                if muted { theme::muted() } else { theme::ink() },
            )
            .grow(1.0)
            .min_w(0.0),
        );
    }
    row_el
}

const MAX_MARKDOWN_CACHE: usize = 16;
const MAX_MARKDOWN_CACHE_BYTES: usize = 512 * 1024;
const MAX_MARKDOWN_ENTRY_BYTES: usize = 128 * 1024;

#[derive(Default)]
struct MarkdownCache {
    entries: std::collections::VecDeque<(String, std::sync::Arc<crate::markdown::MarkdownDoc>)>,
    total_bytes: usize,
}

thread_local! {
    static MARKDOWN_CACHE: std::cell::RefCell<MarkdownCache> =
        const { std::cell::RefCell::new(MarkdownCache {
            entries: std::collections::VecDeque::new(),
            total_bytes: 0,
        }) };
}

pub(crate) fn clear_markdown_cache() {
    MARKDOWN_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        cache.entries.clear();
        cache.total_bytes = 0;
    });
}

fn cached_markdown_doc(body: &str) -> std::sync::Arc<crate::markdown::MarkdownDoc> {
    if body.len() > MAX_MARKDOWN_ENTRY_BYTES {
        return std::sync::Arc::new(crate::markdown::parse(body));
    }
    MARKDOWN_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some(pos) = cache.entries.iter().position(|(src, _)| src == body) {
            let entry = cache.entries.remove(pos).expect("checked cache position");
            let doc = std::sync::Arc::clone(&entry.1);
            cache.entries.push_back(entry);
            return doc;
        }
        let doc = std::sync::Arc::new(crate::markdown::parse(body));
        while cache.entries.len() >= MAX_MARKDOWN_CACHE
            || cache.total_bytes + body.len() > MAX_MARKDOWN_CACHE_BYTES
        {
            let Some((old, _)) = cache.entries.pop_front() else {
                break;
            };
            cache.total_bytes = cache.total_bytes.saturating_sub(old.len());
        }
        cache.total_bytes = cache.total_bytes.saturating_add(body.len());
        cache
            .entries
            .push_back((body.to_owned(), std::sync::Arc::clone(&doc)));
        doc
    })
}

pub(crate) fn markdown_view(body: &str) -> El {
    let doc = cached_markdown_doc(body);
    markdown_blocks_el(&doc.blocks, 0.0, false)
}
