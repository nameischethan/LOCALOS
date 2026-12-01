//! Chunking, keyword retrieval and extractive summaries. Std-only, no network,
//! no model: this is what keeps Local AI useful when Ollama is not installed
//! and what decides whether a question is supported by the documents at all.

use std::collections::{HashMap, HashSet};

pub const CHUNK_CHARS: usize = 1200;
pub const CHUNK_OVERLAP: usize = 150;

#[derive(Clone, Debug)]
pub struct Chunk {
    pub doc_id: String,
    pub doc_name: String,
    pub index: usize,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct Hit {
    pub doc_id: String,
    pub doc_name: String,
    pub index: usize,
    pub score: f64,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct Retrieval {
    pub hits: Vec<Hit>,
    /// Fraction of the question's meaningful terms found in the best chunk.
    pub coverage: f64,
}

impl Retrieval {
    /// A question counts as supported by the documents when something matched
    /// and at least half of its meaningful terms appear in the best passage.
    pub fn is_supported(&self) -> bool {
        !self.hits.is_empty() && self.coverage >= 0.5
    }
}

const STOP_WORDS: &[&str] = &[
    "the", "an", "and", "or", "of", "to", "in", "on", "for", "with", "is", "are", "was", "were",
    "be", "been", "it", "this", "that", "these", "those", "what", "which", "who", "whom", "how",
    "why", "when", "where", "do", "does", "did", "can", "could", "should", "would", "about",
    "from", "by", "as", "at", "into", "me", "my", "you", "your", "tell", "explain", "please",
    "give", "list", "there", "their", "has", "have", "had", "any",
];

pub fn chunk_text(text: &str) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut current = String::new();
    for paragraph in text.split("\n\n") {
        let paragraph = paragraph.trim();
        if paragraph.is_empty() {
            continue;
        }
        if paragraph.chars().count() > CHUNK_CHARS {
            if !current.is_empty() {
                chunks.push(std::mem::take(&mut current));
            }
            let chars: Vec<char> = paragraph.chars().collect();
            let mut start = 0;
            while start < chars.len() {
                let end = (start + CHUNK_CHARS).min(chars.len());
                chunks.push(chars[start..end].iter().collect());
                if end == chars.len() {
                    break;
                }
                start = end - CHUNK_OVERLAP;
            }
            continue;
        }
        if !current.is_empty()
            && current.chars().count() + paragraph.chars().count() + 2 > CHUNK_CHARS
        {
            chunks.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push_str("\n\n");
        }
        current.push_str(paragraph);
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

fn stem(token: &str) -> String {
    let lower = token.to_lowercase();
    if lower.len() > 3 && lower.ends_with('s') && !lower.ends_with("ss") {
        lower[..lower.len() - 1].to_string()
    } else {
        lower
    }
}

pub fn tokenize(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|t| t.chars().count() >= 2)
        .map(stem)
        .collect()
}

pub fn query_terms(question: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    tokenize(question)
        .into_iter()
        .filter(|t| !STOP_WORDS.contains(&t.as_str()) && seen.insert(t.clone()))
        .collect()
}

/// True for "summarize this", "what is this about", "key points" style questions.
pub fn is_overview_question(question: &str) -> bool {
    let q = question.to_lowercase();
    [
        "summar",
        "overview",
        "key point",
        "main point",
        "main idea",
        "tl;dr",
        "tldr",
        "what is this about",
        "what's this about",
        "gist",
    ]
    .iter()
    .any(|needle| q.contains(needle))
}

pub fn retrieve(question: &str, chunks: &[Chunk], top_k: usize) -> Retrieval {
    let terms = query_terms(question);
    if terms.is_empty() || chunks.is_empty() {
        return Retrieval::default();
    }

    let token_counts: Vec<HashMap<String, usize>> = chunks
        .iter()
        .map(|chunk| {
            let mut counts = HashMap::new();
            for token in tokenize(&chunk.text) {
                *counts.entry(token).or_insert(0) += 1;
            }
            counts
        })
        .collect();

    let total = chunks.len() as f64;
    let idf: HashMap<&String, f64> = terms
        .iter()
        .map(|term| {
            let df = token_counts.iter().filter(|c| c.contains_key(term)).count() as f64;
            (term, (1.0 + (total - df + 0.5) / (df + 0.5)).ln())
        })
        .collect();

    let mut scored: Vec<(usize, f64)> = token_counts
        .iter()
        .enumerate()
        .map(|(i, counts)| {
            let score = terms
                .iter()
                .filter_map(|term| {
                    counts
                        .get(term)
                        .map(|&tf| idf[term] * (1.0 + (tf as f64).ln()))
                })
                .sum::<f64>();
            (i, score)
        })
        .filter(|(_, score)| *score > 0.0)
        .collect();
    scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    scored.truncate(top_k);

    let coverage = scored
        .first()
        .map(|(i, _)| {
            let found = terms
                .iter()
                .filter(|t| token_counts[*i].contains_key(*t))
                .count();
            found as f64 / terms.len() as f64
        })
        .unwrap_or(0.0);

    let hits = scored
        .into_iter()
        .map(|(i, score)| Hit {
            doc_id: chunks[i].doc_id.clone(),
            doc_name: chunks[i].doc_name.clone(),
            index: chunks[i].index,
            score,
            text: chunks[i].text.clone(),
        })
        .collect();

    Retrieval { hits, coverage }
}

fn split_sentences(text: &str) -> Vec<String> {
    let mut sentences = Vec::new();
    let mut current = String::new();
    for c in text.chars() {
        current.push(c);
        if matches!(c, '.' | '!' | '?' | '\n') {
            let s = current.trim().to_string();
            if s.chars().count() >= 25 {
                sentences.push(s);
            }
            current.clear();
        }
    }
    let rest = current.trim().to_string();
    if rest.chars().count() >= 25 {
        sentences.push(rest);
    }
    sentences
}

/// Pick the most "central" sentences (by frequency of non-stop-word terms),
/// returned in their original order. A real, model-free fallback summary.
pub fn extractive_summary(text: &str, max_sentences: usize) -> Vec<String> {
    let sentences = split_sentences(text);
    if sentences.len() <= max_sentences {
        return sentences;
    }
    let mut frequency: HashMap<String, usize> = HashMap::new();
    for token in tokenize(text) {
        if !STOP_WORDS.contains(&token.as_str()) {
            *frequency.entry(token).or_insert(0) += 1;
        }
    }
    let mut scored: Vec<(usize, f64)> = sentences
        .iter()
        .enumerate()
        .map(|(i, sentence)| {
            let tokens: Vec<String> = tokenize(sentence)
                .into_iter()
                .filter(|t| !STOP_WORDS.contains(&t.as_str()))
                .collect();
            let sum: usize = tokens
                .iter()
                .map(|t| frequency.get(t).copied().unwrap_or(0))
                .sum();
            (i, sum as f64 / (tokens.len().max(1) as f64).sqrt())
        })
        .collect();
    scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    let mut picked: Vec<usize> = scored
        .into_iter()
        .take(max_sentences)
        .map(|(i, _)| i)
        .collect();
    picked.sort_unstable();
    picked.into_iter().map(|i| sentences[i].clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunks_from(texts: &[&str]) -> Vec<Chunk> {
        texts
            .iter()
            .enumerate()
            .map(|(i, t)| Chunk {
                doc_id: "d1".into(),
                doc_name: "notes.txt".into(),
                index: i,
                text: t.to_string(),
            })
            .collect()
    }

    #[test]
    fn chunking_respects_size_and_keeps_text() {
        let para = "word ".repeat(100);
        let text = format!("{para}\n\n{para}\n\n{para}");
        let chunks = chunk_text(&text);
        assert!(chunks.len() >= 2);
        assert!(chunks.iter().all(|c| c.chars().count() <= CHUNK_CHARS + 4));
        let long = "x".repeat(5000);
        let chunks = chunk_text(&long);
        assert!(chunks.len() >= 4);
        assert!(chunks.iter().all(|c| c.chars().count() <= CHUNK_CHARS));
    }

    #[test]
    fn chunking_handles_multibyte_text() {
        let text = "é".repeat(3000);
        let chunks = chunk_text(&text);
        assert!(chunks.iter().all(|c| c.chars().all(|ch| ch == 'é')));
    }

    #[test]
    fn finds_the_relevant_chunk() {
        let chunks = chunks_from(&[
            "The library opens at nine and closes at five on weekdays.",
            "Hostel mess timings: breakfast at 8, lunch at 1, dinner at 8 in the evening.",
            "The football ground is booked on Saturdays.",
        ]);
        let result = retrieve("When is dinner in the mess?", &chunks, 3);
        assert!(result.is_supported());
        assert_eq!(result.hits[0].index, 1);
    }

    #[test]
    fn unsupported_question_is_detected() {
        let chunks = chunks_from(&["The library opens at nine and closes at five on weekdays."]);
        let result = retrieve("What is the capital of Mongolia?", &chunks, 3);
        assert!(!result.is_supported());
    }

    #[test]
    fn partial_overlap_is_not_enough() {
        let chunks = chunks_from(&["The library opens at nine."]);
        // Only "library" matches out of four meaningful terms.
        let result = retrieve("library tuition fees scholarship deadline", &chunks, 3);
        assert!(!result.is_supported());
    }

    #[test]
    fn plural_forms_match() {
        let chunks = chunks_from(&["Students must submit assignments before the deadline."]);
        let result = retrieve("assignment deadlines", &chunks, 3);
        assert!(result.is_supported());
    }

    #[test]
    fn empty_inputs_are_safe() {
        assert!(!retrieve("", &chunks_from(&["text"]), 3).is_supported());
        assert!(!retrieve("anything", &[], 3).is_supported());
        assert!(!retrieve("the and of", &chunks_from(&["the and of"]), 3).is_supported());
    }

    #[test]
    fn overview_questions_are_detected() {
        assert!(is_overview_question("Summarize this document"));
        assert!(is_overview_question("What are the key points?"));
        assert!(!is_overview_question("When is the deadline?"));
    }

    #[test]
    fn extractive_summary_is_ordered_and_bounded() {
        let text = "Rust is a systems programming language focused on safety. \
                    Rust guarantees memory safety without a garbage collector. \
                    Bananas are yellow and grow in warm climates around the world. \
                    The Rust compiler enforces ownership rules at compile time. \
                    Many developers choose Rust for safety and performance reasons.";
        let summary = extractive_summary(text, 2);
        assert_eq!(summary.len(), 2);
        assert!(summary.iter().all(|s| s.contains("Rust")));
        assert!(extractive_summary("short.", 3).is_empty());
    }
}
