//! Looks inside one generated function, without what the others contain.

/// The body of the function with this name and this signature.
pub fn body_of<'a>(code: &'a str, name: &str, signature: &str) -> &'a str {
    let opening = format!("pub fn {name}{signature}\n");
    let (_, after) = code
        .split_once(&opening)
        .unwrap_or_else(|| panic!("no {name}"));
    after.split_once("\n}\n").map_or(after, |(body, _)| body)
}

/// Whether the body is made of these lines and the ones that close it, in this order.
pub fn has_in_order(body: &str, lines: &[&str]) -> bool {
    let mut found = body.lines().map(str::trim);
    lines.iter().all(|line| found.next() == Some(*line))
}
