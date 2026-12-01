//! Local AI over local documents.
//!
//! Documents are read and indexed in memory on this device. Retrieval is a
//! plain keyword/BM25-style ranking (`retrieval.rs`) that works with no model
//! installed. If a local Ollama server is reachable, the best passages are sent
//! to it (loopback only) to phrase an answer. Document text never leaves the
//! machine and no paid API is involved.
//!
//! Answer kinds shown to the user:
//! * `document`    – answered by the model strictly from retrieved passages;
//! * `excerpts`    – no model available: the matching passages themselves;
//! * `unsupported` – the documents do not appear to contain the answer.

pub mod extract;
pub mod ollama;
pub mod retrieval;

use std::sync::Mutex;

use serde::Serialize;
use uuid::Uuid;

use crate::error::{CoreError, Result};
use ollama::{AiStatus, OllamaConfig};
use retrieval::{extractive_summary, is_overview_question, retrieve, Chunk};

const MAX_DOCUMENTS: usize = 50;
const TOP_K: usize = 5;
const SUMMARY_CHARS: usize = 12_000;

pub struct Document {
    pub id: String,
    pub name: String,
    pub path: String,
    pub text: String,
    pub chunks: Vec<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DocumentInfo {
    pub id: String,
    pub name: String,
    pub path: String,
    pub kind: String,
    pub char_count: usize,
    pub chunk_count: usize,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AddResult {
    pub added: Vec<DocumentInfo>,
    pub errors: Vec<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub doc_name: String,
    pub chunk_index: usize,
    pub snippet: String,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    /// "document" | "excerpts" | "unsupported"
    pub kind: String,
    pub answer: String,
    pub sources: Vec<Source>,
    pub model: Option<String>,
}

pub struct AiService {
    docs: Mutex<Vec<Document>>,
    http: reqwest::Client,
}

impl Default for AiService {
    fn default() -> Self {
        Self::new()
    }
}

fn info_of(doc: &Document) -> DocumentInfo {
    DocumentInfo {
        id: doc.id.clone(),
        name: doc.name.clone(),
        path: doc.path.clone(),
        kind: if doc.path.to_lowercase().ends_with(".pdf") {
            "pdf".into()
        } else {
            "text".into()
        },
        char_count: doc.text.chars().count(),
        chunk_count: doc.chunks.len(),
    }
}

fn snippet(text: &str) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() > 280 {
        format!("{}…", flat.chars().take(280).collect::<String>())
    } else {
        flat
    }
}

impl AiService {
    pub fn new() -> Self {
        // No redirects: a loopback Ollama URL must never bounce us to another host.
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_default();
        AiService {
            docs: Mutex::new(Vec::new()),
            http,
        }
    }

    fn docs(&self) -> std::sync::MutexGuard<'_, Vec<Document>> {
        self.docs.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn list(&self) -> Vec<DocumentInfo> {
        self.docs().iter().map(info_of).collect()
    }

    pub fn remove(&self, id: &str) {
        self.docs().retain(|d| d.id != id);
    }

    pub async fn add_documents(&self, paths: Vec<String>) -> AddResult {
        let mut added = Vec::new();
        let mut errors = Vec::new();
        for path in paths {
            if self.docs().len() >= MAX_DOCUMENTS {
                errors.push(format!("Limit of {MAX_DOCUMENTS} documents reached"));
                break;
            }
            if self.docs().iter().any(|d| d.path == path) {
                continue;
            }
            let path_for_task = path.clone();
            let extracted = tokio::task::spawn_blocking(move || {
                extract::extract_text(std::path::Path::new(&path_for_task))
            })
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r);
            match extracted {
                Ok(text) => {
                    let name = std::path::Path::new(&path)
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.clone());
                    let chunks = retrieval::chunk_text(&text);
                    let doc = Document {
                        id: Uuid::new_v4().to_string(),
                        name,
                        path,
                        text,
                        chunks,
                    };
                    added.push(info_of(&doc));
                    self.docs().push(doc);
                }
                Err(e) => errors.push(format!("{path}: {e}")),
            }
        }
        AddResult { added, errors }
    }

    pub async fn status(&self, cfg: &OllamaConfig) -> AiStatus {
        ollama::status(&self.http, cfg).await
    }

    fn selected_chunks(&self, doc_ids: &[String]) -> Vec<Chunk> {
        self.docs()
            .iter()
            .filter(|d| doc_ids.is_empty() || doc_ids.contains(&d.id))
            .flat_map(|d| {
                d.chunks.iter().enumerate().map(|(i, text)| Chunk {
                    doc_id: d.id.clone(),
                    doc_name: d.name.clone(),
                    index: i,
                    text: text.clone(),
                })
            })
            .collect()
    }

    /// The model to use, or `None` if Ollama is not running / has no model.
    async fn usable_model(&self, cfg: &OllamaConfig) -> Option<String> {
        let status = ollama::status(&self.http, cfg).await;
        if status.state == "ready" {
            status.selected
        } else {
            None
        }
    }

    pub async fn ask(
        &self,
        cfg: &OllamaConfig,
        question: &str,
        doc_ids: &[String],
    ) -> Result<Answer> {
        let question = question.trim();
        if question.is_empty() {
            return Err(CoreError::Invalid("ask a question first".into()));
        }
        let chunks = self.selected_chunks(doc_ids);
        if chunks.is_empty() {
            return Err(CoreError::Invalid("add at least one document first".into()));
        }

        if is_overview_question(question) {
            let target = if doc_ids.len() == 1 {
                Some(doc_ids[0].clone())
            } else {
                None
            };
            return self.summarize_inner(cfg, doc_ids, target).await;
        }

        let result = retrieve(question, &chunks, TOP_K);
        if !result.is_supported() {
            return Ok(Answer {
                kind: "unsupported".into(),
                answer: "I couldn't find anything about that in the selected documents, so I won't guess. \
                         Try different words, or select more documents."
                    .into(),
                sources: vec![],
                model: None,
            });
        }
        let sources: Vec<Source> = result
            .hits
            .iter()
            .map(|h| Source {
                doc_name: h.doc_name.clone(),
                chunk_index: h.index,
                snippet: snippet(&h.text),
            })
            .collect();

        let Some(model) = self.usable_model(cfg).await else {
            let body = result
                .hits
                .iter()
                .take(3)
                .enumerate()
                .map(|(i, h)| format!("[{}] {} — {}", i + 1, h.doc_name, snippet(&h.text)))
                .collect::<Vec<_>>()
                .join("\n\n");
            return Ok(Answer {
                kind: "excerpts".into(),
                answer: format!(
                    "No local language model is running, so here are the most relevant passages from your documents:\n\n{body}"
                ),
                sources,
                model: None,
            });
        };

        let context = result
            .hits
            .iter()
            .enumerate()
            .map(|(i, h)| format!("[{}] (from {})\n{}", i + 1, h.doc_name, h.text))
            .collect::<Vec<_>>()
            .join("\n\n");
        let system = "You answer questions using ONLY the numbered document excerpts provided. \
                      If the excerpts do not contain the answer, reply with exactly: NOT_IN_DOCUMENTS. \
                      Never use outside knowledge. Cite excerpt numbers like [1].";
        let user = format!("Excerpts:\n\n{context}\n\nQuestion: {question}");
        let reply = ollama::chat(&self.http, cfg, &model, system, &user).await?;

        if reply.trim().starts_with("NOT_IN_DOCUMENTS") {
            return Ok(Answer {
                kind: "unsupported".into(),
                answer: "The documents don't appear to contain a clear answer to that.".into(),
                sources: vec![],
                model: Some(model),
            });
        }
        Ok(Answer {
            kind: "document".into(),
            answer: reply.trim().to_string(),
            sources,
            model: Some(model),
        })
    }

    pub async fn summarize(&self, cfg: &OllamaConfig, doc_id: &str) -> Result<Answer> {
        self.summarize_inner(cfg, &[doc_id.to_string()], Some(doc_id.to_string()))
            .await
    }

    async fn summarize_inner(
        &self,
        cfg: &OllamaConfig,
        doc_ids: &[String],
        single: Option<String>,
    ) -> Result<Answer> {
        let (name, text) = {
            let docs = self.docs();
            let selected: Vec<&Document> = docs
                .iter()
                .filter(|d| match &single {
                    Some(id) => &d.id == id,
                    None => doc_ids.is_empty() || doc_ids.contains(&d.id),
                })
                .collect();
            if selected.is_empty() {
                return Err(CoreError::NotFound("document not found".into()));
            }
            let name = if selected.len() == 1 {
                selected[0].name.clone()
            } else {
                format!("{} documents", selected.len())
            };
            let per_doc = SUMMARY_CHARS / selected.len();
            let text = selected
                .iter()
                .map(|d| sample_text(&d.chunks, per_doc))
                .collect::<Vec<_>>()
                .join("\n\n---\n\n");
            (name, text)
        };

        let sources = vec![Source {
            doc_name: name.clone(),
            chunk_index: 0,
            snippet: snippet(&text),
        }];
        match self.usable_model(cfg).await {
            Some(model) => {
                let system = "Summarize the document text provided as 4-8 concise bullet points. \
                              Use only the provided text; do not add outside information.";
                let reply = ollama::chat(&self.http, cfg, &model, system, &text).await?;
                Ok(Answer {
                    kind: "document".into(),
                    answer: reply.trim().to_string(),
                    sources,
                    model: Some(model),
                })
            }
            None => {
                let sentences = extractive_summary(&text, 6);
                if sentences.is_empty() {
                    return Ok(Answer {
                        kind: "unsupported".into(),
                        answer: "There isn't enough text to summarize.".into(),
                        sources: vec![],
                        model: None,
                    });
                }
                let bullets = sentences
                    .iter()
                    .map(|s| format!("• {s}"))
                    .collect::<Vec<_>>()
                    .join("\n");
                Ok(Answer {
                    kind: "excerpts".into(),
                    answer: format!("No local language model is running, so this is an extractive summary (key sentences taken directly from {name}):\n\n{bullets}"),
                    sources,
                    model: None,
                })
            }
        }
    }
}

/// Take evenly spaced chunks so long documents are covered start to end.
fn sample_text(chunks: &[String], budget: usize) -> String {
    let total: usize = chunks.iter().map(|c| c.chars().count()).sum();
    if total <= budget {
        return chunks.join("\n\n");
    }
    let per_chunk = chunks
        .iter()
        .map(|c| c.chars().count())
        .max()
        .unwrap_or(1)
        .max(1);
    let wanted = (budget / per_chunk).max(1);
    let step = chunks.len() as f64 / wanted as f64;
    (0..wanted)
        .map(|i| chunks[((i as f64 * step) as usize).min(chunks.len() - 1)].as_str())
        .collect::<Vec<_>>()
        .join("\n\n")
}
