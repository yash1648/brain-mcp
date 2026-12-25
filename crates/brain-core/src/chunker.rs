use serde::{Deserialize, Serialize};

use crate::context::estimate_tokens;
use crate::markdown::ParsedNote;
use crate::model::{MemoryType, VerificationStatus};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ChunkConfig {
    pub max_chunk_chars: usize,
    pub overlap_chars: usize,
}

impl Default for ChunkConfig {
    fn default() -> Self {
        Self {
            max_chunk_chars: 1600,
            overlap_chars: 160,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteChunk {
    pub chunk_id: String,
    pub parent_id: String,
    pub rel_path: String,
    pub chunk_index: usize,
    pub heading_path: String,
    pub start_line: usize,
    pub end_line: usize,
    pub content_hash: String,
    pub content: String,
    pub project_id: Option<String>,
    pub memory_type: MemoryType,
    pub verification_status: VerificationStatus,
    pub token_estimate: usize,
}

/// Deterministically splits a parsed Markdown note into bounded, structure-aware chunks.
/// Never splits fenced code blocks mid-block and preserves heading hierarchy + line numbers.
pub fn chunk_note(rel_path: &str, parsed: &ParsedNote, cfg: ChunkConfig) -> Vec<NoteChunk> {
    let body = &parsed.record.content;
    if body.trim().is_empty() {
        return Vec::new();
    }

    let blocks = split_structural_blocks(body);
    let mut chunks = Vec::new();
    let mut cur_buf = String::new();
    let mut cur_heading = parsed.record.title.clone();
    let mut cur_start = 1usize;
    let mut cur_end = 1usize;

    let flush = |chunks: &mut Vec<NoteChunk>,
                 buf: &mut String,
                 heading: &str,
                 start_line: usize,
                 end_line: usize| {
        let trimmed = buf.trim();
        if trimmed.is_empty() {
            buf.clear();
            return;
        }
        let idx = chunks.len();
        let content_hash = blake3::hash(trimmed.as_bytes()).to_hex().to_string();
        let id_seed = format!("{rel_path}::{heading}::{idx}");
        let chunk_id = format!("chk-{}", &blake3::hash(id_seed.as_bytes()).to_hex()[..16]);
        chunks.push(NoteChunk {
            chunk_id,
            parent_id: parsed.record.id.clone(),
            rel_path: rel_path.to_string(),
            chunk_index: idx,
            heading_path: heading.to_string(),
            start_line,
            end_line,
            content_hash,
            content: trimmed.to_string(),
            project_id: parsed.record.project_id.clone(),
            memory_type: parsed.record.memory_type,
            verification_status: parsed.record.verification_status,
            token_estimate: estimate_tokens(trimmed),
        });
        buf.clear();
    };

    for blk in blocks {
        if let Some(h) = &blk.new_heading {
            if !cur_buf.trim().is_empty() {
                flush(&mut chunks, &mut cur_buf, &cur_heading, cur_start, cur_end);
            }
            cur_heading = h.clone();
            cur_start = blk.start_line;
            cur_end = blk.end_line;
            cur_buf.push_str(&blk.text);
            continue;
        }

        let addition_len = blk.text.chars().count() + 2;
        if !cur_buf.is_empty() && cur_buf.chars().count() + addition_len > cfg.max_chunk_chars {
            let tail_overlap = tail_chars(&cur_buf, cfg.overlap_chars);
            flush(&mut chunks, &mut cur_buf, &cur_heading, cur_start, cur_end);
            if !tail_overlap.is_empty() && !blk.is_code_fence {
                cur_buf.push_str(&tail_overlap);
                cur_buf.push('\n');
            }
            cur_start = blk.start_line;
        }
        if cur_buf.is_empty() {
            cur_start = blk.start_line;
        }
        if !cur_buf.is_empty() {
            cur_buf.push('\n');
        }
        cur_buf.push_str(&blk.text);
        cur_end = blk.end_line;
    }

    if !cur_buf.trim().is_empty() {
        flush(&mut chunks, &mut cur_buf, &cur_heading, cur_start, cur_end);
    }

    chunks
}

struct Block {
    text: String,
    start_line: usize,
    end_line: usize,
    new_heading: Option<String>,
    is_code_fence: bool,
}

fn split_structural_blocks(body: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut heading_stack: Vec<(usize, String)> = Vec::new();
    let mut in_fence = false;
    let mut fence_marker = String::new();

    let mut cur_lines: Vec<&str> = Vec::new();
    let mut cur_start = 1usize;
    let mut cur_is_fence = false;

    let lines: Vec<&str> = body.lines().collect();
    for (idx, &line) in lines.iter().enumerate() {
        let line_no = idx + 1;
        let trimmed = line.trim_start();

        if !in_fence && (trimmed.starts_with("```") || trimmed.starts_with("~~~")) {
            if !cur_lines.is_empty() {
                blocks.push(Block {
                    text: cur_lines.join("\n"),
                    start_line: cur_start,
                    end_line: line_no.saturating_sub(1).max(cur_start),
                    new_heading: None,
                    is_code_fence: cur_is_fence,
                });
                cur_lines.clear();
            }
            in_fence = true;
            fence_marker = trimmed.chars().take(3).collect();
            cur_start = line_no;
            cur_is_fence = true;
            cur_lines.push(line);
            continue;
        }

        if in_fence {
            cur_lines.push(line);
            if trimmed.starts_with(&fence_marker) {
                blocks.push(Block {
                    text: cur_lines.join("\n"),
                    start_line: cur_start,
                    end_line: line_no,
                    new_heading: None,
                    is_code_fence: true,
                });
                cur_lines.clear();
                in_fence = false;
                cur_is_fence = false;
            }
            continue;
        }

        if let Some((level, title)) = parse_atx_heading(trimmed) {
            if !cur_lines.is_empty() {
                blocks.push(Block {
                    text: cur_lines.join("\n"),
                    start_line: cur_start,
                    end_line: line_no.saturating_sub(1).max(cur_start),
                    new_heading: None,
                    is_code_fence: false,
                });
                cur_lines.clear();
            }
            while heading_stack.last().is_some_and(|(l, _)| *l >= level) {
                heading_stack.pop();
            }
            heading_stack.push((level, title));
            let path = heading_stack
                .iter()
                .map(|(_, t)| t.as_str())
                .collect::<Vec<_>>()
                .join(" > ");
            blocks.push(Block {
                text: line.to_string(),
                start_line: line_no,
                end_line: line_no,
                new_heading: Some(path),
                is_code_fence: false,
            });
            cur_start = line_no + 1;
            continue;
        }

        if trimmed.is_empty() {
            if !cur_lines.is_empty() {
                blocks.push(Block {
                    text: cur_lines.join("\n"),
                    start_line: cur_start,
                    end_line: line_no.saturating_sub(1).max(cur_start),
                    new_heading: None,
                    is_code_fence: false,
                });
                cur_lines.clear();
            }
            cur_start = line_no + 1;
        } else {
            if cur_lines.is_empty() {
                cur_start = line_no;
            }
            cur_lines.push(line);
        }
    }

    if !cur_lines.is_empty() {
        blocks.push(Block {
            text: cur_lines.join("\n"),
            start_line: cur_start,
            end_line: lines.len().max(cur_start),
            new_heading: None,
            is_code_fence: cur_is_fence,
        });
    }

    blocks
}

fn parse_atx_heading(trimmed: &str) -> Option<(usize, String)> {
    let hashes = trimmed.chars().take_while(|&c| c == '#').count();
    if (1..=6).contains(&hashes) && trimmed.chars().nth(hashes) == Some(' ') {
        let title = trimmed[hashes..].trim().trim_end_matches('#').trim();
        if !title.is_empty() {
            return Some((hashes, title.to_string()));
        }
    }
    None
}

fn tail_chars(s: &str, n: usize) -> String {
    if n == 0 {
        return String::new();
    }
    let total = s.chars().count();
    if total <= n {
        return s.to_string();
    }
    s.chars().skip(total - n).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::parse_note;

    #[test]
    fn preserves_headings_and_code_fences() {
        let raw = "# Top\n\nIntro paragraph.\n\n## Code\n\n```rust\nfn main() {\n    println!(\"hello\");\n}\n```\n\nTrailing text.\n";
        let parsed = parse_note("test.md", raw).unwrap();
        let chunks = chunk_note(
            "test.md",
            &parsed,
            ChunkConfig {
                max_chunk_chars: 100,
                overlap_chars: 10,
            },
        );
        assert!(chunks.len() >= 2);
        assert!(chunks.iter().any(|c| c.heading_path == "Top > Code"));
        // Code block must stay intact in a single chunk
        let code_chunk = chunks
            .iter()
            .find(|c| c.content.contains("fn main()"))
            .unwrap();
        assert!(code_chunk.content.contains("println!"));
    }
}
