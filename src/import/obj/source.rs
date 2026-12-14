use std::{borrow::Cow, str};

use anyhow::{Context, Result};

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
pub enum Normal {
    Explicit,
    Flat(usize),
    Smooth(u32),
}

#[derive(Clone, Copy)]
pub struct Corner {
    pub normal: Normal,
    pub has_uv: bool,
}

pub fn prepare(bytes: &[u8]) -> Result<(Cow<'_, str>, Vec<Corner>)> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let input = str::from_utf8(bytes).context("OBJ 文件不是 UTF-8 文本")?;
    let mut normalized = None;
    let mut corners = Vec::new();
    let mut smoothing = 0;
    let mut offset = 0;
    for line in input.split_inclusive('\n') {
        let trimmed = line.trim_start();
        let content = trim_comment(trimmed);
        let (keyword, arguments) = content
            .split_once(char::is_whitespace)
            .unwrap_or((content, ""));
        let arguments = arguments.trim();
        let rewrite = match keyword {
            "l" | "p" => Some(""),
            "mtllib" | "usemtl" => (trimmed.as_bytes().get(keyword.len()) != Some(&b' ')
                || content.len() != trimmed.len())
            .then_some(keyword),
            "s" => {
                smoothing = match arguments {
                    "on" => 1,
                    other => other.parse().unwrap_or(0),
                };
                None
            }
            "f" => {
                let start = corners.len();
                let generated = if smoothing == 0 {
                    Normal::Flat(start)
                } else {
                    Normal::Smooth(smoothing)
                };
                // tobj replaces absent corner indices when the file defines any UVs or normals.
                corners.extend(arguments.split_whitespace().map(|corner| {
                    let mut attributes = corner.split('/').skip(1);
                    let has_uv = attributes.next().is_some_and(|index| !index.is_empty());
                    let has_normal = attributes.next().is_some_and(|index| !index.is_empty());
                    Corner {
                        has_uv,
                        normal: if has_normal {
                            Normal::Explicit
                        } else {
                            generated
                        },
                    }
                }));
                if corners.len() - start < 3 {
                    corners.truncate(start);
                }
                (content.len() != trimmed.len()).then_some(keyword)
            }
            _ => None,
        };
        if let Some(keyword) = rewrite {
            // Keep ordinary files borrowed and preserve spaces inside material and file names.
            let output = normalized.get_or_insert_with(|| input[..offset].to_owned());
            if !keyword.is_empty() {
                output.push_str(keyword);
                output.push(' ');
                output.push_str(arguments);
            }
            output.push('\n');
        } else if let Some(output) = &mut normalized {
            output.push_str(line);
        }
        offset += line.len();
    }
    Ok((normalized.map_or(Cow::Borrowed(input), Cow::Owned), corners))
}

fn trim_comment(line: &str) -> &str {
    for (index, _) in line.match_indices('#') {
        if index == 0 || line[..index].ends_with(char::is_whitespace) {
            return &line[..index];
        }
    }
    line
}
