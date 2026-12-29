use super::*;

pub(super) fn generator_catalog_output(input: &SearchInput<'_>, filter: &str) -> SearchOutput {
    let tokens: Vec<String> = filter
        .split_whitespace()
        .map(|token| token.to_ascii_lowercase())
        .collect();
    let rows = crate::eval::generators::CATALOG
        .iter()
        .filter(|entry| {
            if tokens.is_empty() {
                return true;
            }
            let haystack = format!(
                "{} {} {} {}",
                entry.title, entry.subtitle, entry.fill, entry.keywords
            )
            .to_ascii_lowercase();
            tokens.iter().all(|token| haystack.contains(token))
        })
        .take(input.max_rows)
        .map(|entry| {
            ResultRow::new(
                format!("generator:{}", entry.fill.trim().replace(' ', "-")),
                RowKind::Generator,
                entry.title,
                entry.subtitle,
                Action::CompleteQuery {
                    query: entry.fill.to_owned(),
                },
            )
            .in_section(Section::Generators)
        })
        .collect();
    SearchOutput {
        rows,
        calc_error: None,
    }
}
