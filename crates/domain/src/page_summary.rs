//! Counts the kinds of content announced after a web page loads.

// Holds the structure found in the current document.
#[derive(Default)]
pub struct PageSummary {
    pub landmarks: usize,
    pub headings: usize,
    pub forms: usize,
    pub tables: usize,
    pub links: usize,
    pub partial: bool,
}
