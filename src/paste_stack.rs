//! Sequential clipboard paste stack helpers (bounded text queue persisted in local state).

pub const MAX_PASTE_STACK_ITEMS: usize = 20;
pub const MAX_PASTE_STACK_CHARS: usize = 16_000;

fn sanitize(text: &str) -> String {
    text.chars().take(MAX_PASTE_STACK_CHARS).collect()
}

/// True when `text` is already queued (after applying the same length bound as storage).
pub fn contains(stack: &[String], text: &str) -> bool {
    let clean = sanitize(text);
    stack.iter().any(|item| item == &clean)
}

/// Add `text` to the end of the stack. Returns the new stack length.
/// Duplicate text is ignored (existing order is kept); empty text and overflow are errors.
pub fn add(stack: &mut Vec<String>, text: &str) -> Result<usize, String> {
    let clean = sanitize(text);
    if clean.trim().is_empty() {
        return Err("Nothing to add to the paste stack".to_owned());
    }
    if stack.iter().any(|item| item == &clean) {
        return Ok(stack.len());
    }
    if stack.len() >= MAX_PASTE_STACK_ITEMS {
        return Err(format!(
            "Paste stack is limited to {MAX_PASTE_STACK_ITEMS} items"
        ));
    }
    stack.push(clean);
    Ok(stack.len())
}

/// Remove `text` from the stack, returning true when an item was removed.
pub fn remove(stack: &mut Vec<String>, text: &str) -> bool {
    let clean = sanitize(text);
    if let Some(pos) = stack.iter().position(|item| item == &clean) {
        stack.remove(pos);
        true
    } else {
        false
    }
}

/// Text of the next item to paste, without removing it.
pub fn next(stack: &[String]) -> Option<&str> {
    stack.first().map(String::as_str)
}

/// Compact single-line preview for rows and notices.
pub fn preview(text: &str, max_chars: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= max_chars {
        line
    } else {
        let mut out: String = line.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_dedupes_limits_and_sanitizes() {
        let mut stack = Vec::new();
        assert_eq!(add(&mut stack, "one").unwrap(), 1);
        assert_eq!(add(&mut stack, "two").unwrap(), 2);
        assert_eq!(add(&mut stack, "one").unwrap(), 2);
        assert_eq!(stack, vec!["one", "two"]);
        assert!(add(&mut stack, "   ").is_err());
        assert!(contains(&stack, "one"));
        assert!(!contains(&stack, "three"));

        let mut full = Vec::new();
        for i in 0..MAX_PASTE_STACK_ITEMS {
            add(&mut full, &format!("item {i}")).unwrap();
        }
        let err = add(&mut full, "overflow").unwrap_err();
        assert!(err.contains("limited to 20"));
        // Existing items remain addable as no-ops even when full.
        assert_eq!(add(&mut full, "item 0").unwrap(), MAX_PASTE_STACK_ITEMS);

        let mut long = Vec::new();
        let huge = "x".repeat(MAX_PASTE_STACK_CHARS + 100);
        add(&mut long, &huge).unwrap();
        assert_eq!(long[0].chars().count(), MAX_PASTE_STACK_CHARS);
    }

    #[test]
    fn remove_and_pop_preserve_order() {
        let mut stack = vec!["a".into(), "b".into(), "c".into()];
        assert_eq!(next(&stack), Some("a"));
        assert!(remove(&mut stack, "b"));
        assert!(!remove(&mut stack, "b"));
        assert_eq!(stack, vec!["a", "c"]);
        assert_eq!(next(&stack), Some("a"));
        assert!(remove(&mut stack, "a"));
        assert!(remove(&mut stack, "c"));
        assert_eq!(next(&stack), None);
        assert_eq!(preview("hello\n  world", 20), "hello world");
        assert_eq!(preview("hello world", 8), "hello w…");
    }
}
