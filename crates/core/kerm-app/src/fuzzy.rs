//! Locale-agnostic in-memory fuzzy matching powered by `nucleo-matcher`.
//!
//! Provides a reusable [`FuzzyMatcher`] scratch buffer and pre-compiled [`FuzzyQuery`]
//! using smart case-sensitivity and smart Unicode normalization across all `kerm` TUIs.

use std::fmt;

use nucleo_matcher::{
    Config, Matcher, Utf32Str,
    pattern::{CaseMatching, Normalization, Pattern},
};

/// Normalizes a Unicode character by folding diacritics to its base character via
/// `nucleo-matcher` (e.g. `'é'` -> `'e'`, `'Ç'` -> `'C'`).
#[must_use]
pub fn normalize_char(c: char) -> char {
    nucleo_matcher::chars::normalize(c)
}

/// Pre-compiled multi-term fuzzy search query using smart case and Unicode normalization.
///
/// Compile once per filter pass and reuse across all candidates via [`FuzzyMatcher`].
#[derive(Debug, Clone)]
pub struct FuzzyQuery {
    pattern: Pattern,
}

impl FuzzyQuery {
    /// Compiles `query` with [`CaseMatching::Smart`] and [`Normalization::Smart`].
    #[must_use]
    pub fn new(query: &str) -> Self {
        Self {
            pattern: Pattern::parse(query, CaseMatching::Smart, Normalization::Smart),
        }
    }

    /// Compiles `query` with [`CaseMatching::Ignore`] and unconditional Unicode diacritic
    /// normalization for bidirectional case- and diacritic-insensitive matching (e.g. `"rene"` ↔
    /// `"René"`).
    #[must_use]
    pub fn new_normalized(query: &str) -> Self {
        let normalized: String = query.chars().map(normalize_char).collect();
        Self {
            pattern: Pattern::parse(&normalized, CaseMatching::Ignore, Normalization::Smart),
        }
    }

    /// Returns `true` when the query has no searchable terms (empty or whitespace-only).
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.pattern.atoms.is_empty()
    }
}

/// Reusable fuzzy matcher holding a `nucleo-matcher` engine and UTF-32 scratch buffer.
///
/// Construct once outside a candidate loop and reuse across all candidates to avoid
/// per-item heap allocations.
pub struct FuzzyMatcher {
    matcher: Matcher,
    buf: Vec<char>,
}

impl fmt::Debug for FuzzyMatcher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FuzzyMatcher").finish_non_exhaustive()
    }
}

impl Default for FuzzyMatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl FuzzyMatcher {
    /// Creates a new matcher initialized with [`Config::DEFAULT`].
    #[must_use]
    pub fn new() -> Self {
        Self {
            matcher: Matcher::new(Config::DEFAULT),
            buf: Vec::new(),
        }
    }

    /// Scores `candidate` against `query`.
    ///
    /// Returns `Some(0)` when `query.is_empty()`, `None` when `candidate` does not match,
    /// and `Some(score)` (higher is better) when it matches.
    #[must_use]
    pub fn score(&mut self, candidate: &str, query: &FuzzyQuery) -> Option<u32> {
        if query.is_empty() {
            return Some(0);
        }
        if candidate.is_empty() {
            return None;
        }
        self.buf.clear();
        let haystack = Utf32Str::new(candidate, &mut self.buf);
        query.pattern.score(haystack, &mut self.matcher)
    }

    /// Scores multiple candidate fields against `query`, returning the highest score.
    ///
    /// Empty candidate fields are ignored when `query` is non-empty. Returns `Some(0)`
    /// when `query.is_empty()`.
    #[must_use]
    pub fn score_any(&mut self, candidates: &[&str], query: &FuzzyQuery) -> Option<u32> {
        if query.is_empty() {
            return Some(0);
        }
        candidates
            .iter()
            .filter(|candidate| !candidate.is_empty())
            .filter_map(|candidate| self.score(candidate, query))
            .max()
    }

    /// Scores `candidate` against `query` and writes sorted, unique matched character
    /// indices into `out`.
    ///
    /// `out` is always cleared first. Returns `Some(0)` with empty `out` when `query.is_empty()`.
    #[must_use]
    pub fn indices(
        &mut self,
        candidate: &str,
        query: &FuzzyQuery,
        out: &mut Vec<u32>,
    ) -> Option<u32> {
        out.clear();
        if query.is_empty() {
            return Some(0);
        }
        if candidate.is_empty() {
            return None;
        }
        self.buf.clear();
        let haystack = Utf32Str::new(candidate, &mut self.buf);
        let score = query.pattern.indices(haystack, &mut self.matcher, out)?;
        out.sort_unstable();
        out.dedup();
        Some(score)
    }
}

#[cfg(test)]
mod tests {
    use super::{FuzzyMatcher, FuzzyQuery};

    #[test]
    fn prefers_word_boundary_matches_over_scattered_subsequences() {
        let mut matcher = FuzzyMatcher::new();
        let query = FuzzyQuery::new("tk");

        let boundary = matcher.score("test-kompanion", &query);
        let scattered = matcher.score("attack-plan", &query);

        assert!(
            boundary.is_some() && scattered.is_some(),
            "expected both candidates to match: boundary={boundary:?}, scattered={scattered:?}"
        );
        assert!(
            boundary > scattered,
            "expected word-boundary match ({boundary:?}) to outrank scattered match ({scattered:?})"
        );
    }

    #[test]
    fn smart_case_matching_is_insensitive_for_lowercase_and_sensitive_for_uppercase() {
        let mut matcher = FuzzyMatcher::new();

        let lower = FuzzyQuery::new("dev");
        assert!(matcher.score("DevOps", &lower).is_some());
        assert!(matcher.score("devops", &lower).is_some());

        let upper = FuzzyQuery::new("Dev");
        assert!(matcher.score("DevOps", &upper).is_some());
        assert_eq!(matcher.score("devops", &upper), None);
    }

    #[test]
    fn smart_normalization_folds_accents_unless_query_has_accent() {
        let mut matcher = FuzzyMatcher::new();

        let plain = FuzzyQuery::new("cafe");
        assert!(matcher.score("café", &plain).is_some());
        assert!(matcher.score("Cafe", &plain).is_some());

        let accented = FuzzyQuery::new("café");
        assert!(matcher.score("café", &accented).is_some());
        assert_eq!(matcher.score("cafe", &accented), None);
    }

    #[test]
    fn normalized_query_matches_diacritics_and_case_bidirectionally() {
        let mut matcher = FuzzyMatcher::new();

        let plain_rene = FuzzyQuery::new_normalized("rene");
        assert!(matcher.score("René", &plain_rene).is_some());
        assert!(matcher.score("rené", &plain_rene).is_some());

        let accented_lower = FuzzyQuery::new_normalized("rené");
        assert!(matcher.score("rene", &accented_lower).is_some());
        assert!(matcher.score("René", &accented_lower).is_some());

        let accented_upper = FuzzyQuery::new_normalized("René");
        assert!(matcher.score("rene", &accented_upper).is_some());
        assert!(matcher.score("RENÉ", &accented_upper).is_some());

        let plain_heloise = FuzzyQuery::new_normalized("heloise");
        assert!(matcher.score("Héloïse", &plain_heloise).is_some());

        let accented_heloise = FuzzyQuery::new_normalized("Héloïse");
        assert!(matcher.score("heloise", &accented_heloise).is_some());

        let accented_francois = FuzzyQuery::new_normalized("François");
        assert!(matcher.score("francois", &accented_francois).is_some());
    }

    #[test]
    fn multi_term_query_matches_all_terms_in_any_order() {
        let mut matcher = FuzzyMatcher::new();
        let query = FuzzyQuery::new("ops alert");

        assert!(matcher.score("Ops & Alerts", &query).is_some());
        assert!(matcher.score("Alerting Ops", &query).is_some());
        assert_eq!(matcher.score("Ops General", &query), None);
    }

    #[test]
    fn score_any_returns_highest_matching_field_score() {
        let mut matcher = FuzzyMatcher::new();
        let query = FuzzyQuery::new("dev");

        let exact = matcher.score("dev", &query);
        let combined = matcher.score_any(&["", "random-channel", "dev", "my-dev-notes"], &query);
        assert_eq!(combined, exact);
        assert_eq!(matcher.score_any(&["", "general", "ops"], &query), None);
    }

    #[test]
    fn indices_returns_sorted_unique_matched_character_positions() {
        let mut matcher = FuzzyMatcher::new();
        let query = FuzzyQuery::new("tk");
        let mut positions = vec![99, 100];

        let score = matcher.indices("test-kompanion", &query, &mut positions);
        assert!(score.is_some());
        assert_eq!(positions, vec![0, 5]);

        let multi = FuzzyQuery::new("ops alert");
        let multi_score = matcher.indices("Ops & Alerts", &multi, &mut positions);
        assert!(multi_score.is_some());
        assert!(positions.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(positions, vec![0, 1, 2, 6, 7, 8, 9, 10]);
    }

    #[test]
    fn empty_and_whitespace_queries_are_reported_empty_and_score_zero() {
        let mut matcher = FuzzyMatcher::new();
        let empty = FuzzyQuery::new("   ");
        assert!(empty.is_empty());
        assert_eq!(matcher.score("anything", &empty), Some(0));
        assert_eq!(matcher.score_any(&["a", "b"], &empty), Some(0));

        let mut positions = vec![1, 2];
        assert_eq!(matcher.indices("anything", &empty, &mut positions), Some(0));
        assert_eq!(positions, Vec::<u32>::new());
    }
}
