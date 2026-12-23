//! Model catalog and detection of GGUF files that are already on this computer.
//!
//! Detection only looks in the folders that common local-AI tools use for their
//! own downloads (llama.cpp, Hugging Face, LM Studio, Ollama) plus TidyAI's own
//! models folder. It reads file names, sizes and the 4-byte GGUF header, never
//! anything else, and it never touches the user's documents.

use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    env, fs,
    io::Read,
    path::{Path, PathBuf},
};

/// A model TidyAI knows how to download.
#[derive(Debug, Clone, Copy)]
pub struct CatalogModel {
    pub id: &'static str,
    pub name: &'static str,
    pub quant: &'static str,
    /// One line for people choosing between models.
    pub summary: &'static str,
    /// Memory the computer should have, so other apps keep working.
    pub min_memory_gb: u64,
    pub file: &'static str,
    pub url: &'static str,
    pub bytes: u64,
    /// Pinned, so TidyAI refuses a file that was changed after this release.
    pub sha256: &'static str,
}

impl CatalogModel {
    /// Free disk space to ask for: the file plus some room for everything else.
    pub fn space_needed(&self) -> u64 {
        self.bytes + 1_000_000_000
    }
}

pub const SMALL: CatalogModel = CatalogModel {
    id: "qwen3.5-2b",
    name: "Qwen3.5 2B",
    quant: "Q4_K_M",
    summary: "Fastest. Best for older or smaller computers.",
    min_memory_gb: 4,
    file: "Qwen3.5-2B-Q4_K_M.gguf",
    url: "https://huggingface.co/unsloth/Qwen3.5-2B-GGUF/resolve/f6d5376be1edb4d416d56da11e5397a961aca8ae/Qwen3.5-2B-Q4_K_M.gguf",
    bytes: 1_280_835_840,
    sha256: "aaf42c8b7c3cab2bf3d69c355048d4a0ee9973d48f16c731c0520ee914699223",
};

pub const STANDARD: CatalogModel = CatalogModel {
    id: "qwen3-4b",
    name: "Qwen3 4B",
    quant: "Q4_K_M",
    summary: "Good balance of speed and accuracy.",
    min_memory_gb: 8,
    file: "Qwen3-4B-Q4_K_M.gguf",
    url: "https://huggingface.co/Qwen/Qwen3-4B-GGUF/resolve/bc640142c66e1fdd12af0bd68f40445458f3869b/Qwen3-4B-Q4_K_M.gguf",
    bytes: 2_497_280_256,
    sha256: "7485fe6f11af29433bc51cab58009521f205840f5b4ae3a32fa7f92e8534fdf5",
};

pub const LARGE: CatalogModel = CatalogModel {
    id: "qwen3-8b",
    name: "Qwen3 8B",
    quant: "Q4_K_M",
    summary: "Most capable. Needs a strong graphics card to be quick.",
    min_memory_gb: 16,
    file: "Qwen3-8B-Q4_K_M.gguf",
    url: "https://huggingface.co/Qwen/Qwen3-8B-GGUF/resolve/7c41481f57cb95916b40956ab2f0b139b296d974/Qwen3-8B-Q4_K_M.gguf",
    bytes: 5_027_783_488,
    sha256: "d98cdcbd03e17ce47681435b5150e34c1417f50b5c0019dd560e4882c5745785",
};

/// Every model on offer, smallest first.
pub const CATALOG: [CatalogModel; 3] = [SMALL, STANDARD, LARGE];

pub fn by_id(id: &str) -> Option<CatalogModel> {
    CATALOG.into_iter().find(|m| m.id == id)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FoundModel {
    pub path: PathBuf,
    /// A readable name such as "Qwen3 4B".
    pub name: String,
    /// The quantization, such as "Q4_K_M", when the file name says it.
    pub quant: Option<String>,
    pub size_bytes: u64,
    /// Which tool downloaded it, such as "llama.cpp cache".
    pub source: String,
    /// True for the model TidyAI would download for this machine anyway.
    pub recommended: bool,
}

/// Where to look. Each entry is (label, folder, how deep to search).
pub fn search_locations(
    home: &Path,
    cache_dir: Option<&Path>,
    app_models: &Path,
) -> Vec<(String, PathBuf, usize)> {
    let mut out = vec![("TidyAI".to_string(), app_models.to_path_buf(), 1)];

    let llama_cache = env::var_os("LLAMA_CACHE")
        .map(PathBuf::from)
        .or_else(|| cache_dir.map(|c| c.join("llama.cpp")));
    if let Some(dir) = llama_cache {
        out.push(("llama.cpp cache".into(), dir, 2));
    }
    // llama.cpp used ~/.cache on every platform before it moved to the OS cache folder.
    out.push((
        "llama.cpp cache".into(),
        home.join(".cache").join("llama.cpp"),
        2,
    ));

    let hf = env::var_os("HF_HUB_CACHE")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HF_HOME").map(|h| PathBuf::from(h).join("hub")))
        .unwrap_or_else(|| home.join(".cache").join("huggingface").join("hub"));
    out.push(("Hugging Face cache".into(), hf, 5));

    out.push(("LM Studio".into(), home.join(".lmstudio").join("models"), 4));
    out.push((
        "LM Studio".into(),
        home.join(".cache").join("lm-studio").join("models"),
        4,
    ));
    out
}

/// Find GGUF model files in `locations`, plus models pulled with Ollama.
pub fn detect(
    locations: &[(String, PathBuf, usize)],
    ollama_dir: &Path,
    rec: &CatalogModel,
) -> Vec<FoundModel> {
    let mut seen = HashSet::new();
    let mut found = Vec::new();

    for (label, dir, depth) in locations {
        let mut files = Vec::new();
        walk_gguf(dir, *depth, &mut files);
        for path in files {
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            push_found(&mut found, &mut seen, path, &name, label, rec);
        }
    }

    for (tag, blob) in ollama_models(ollama_dir) {
        push_found(&mut found, &mut seen, blob, &tag, "Ollama", rec);
    }

    // Recommended first, then larger (usually better) models.
    found.sort_by(|a, b| {
        b.recommended
            .cmp(&a.recommended)
            .then(b.size_bytes.cmp(&a.size_bytes))
    });
    found
}

fn push_found(
    found: &mut Vec<FoundModel>,
    seen: &mut HashSet<PathBuf>,
    path: PathBuf,
    label_name: &str,
    source: &str,
    rec: &CatalogModel,
) {
    let real = path.canonicalize().unwrap_or_else(|_| path.clone());
    if !seen.insert(real) || !is_gguf(&path) {
        return;
    }
    let lower = label_name.to_lowercase();
    // Vision projectors and embedding models can't plan anything.
    if lower.contains("mmproj") || lower.contains("embed") || lower.contains("rerank") {
        return;
    }
    let Ok(meta) = fs::metadata(&path) else {
        return;
    };
    let (name, quant) = describe(label_name);
    let recommended = name.eq_ignore_ascii_case(rec.name)
        && quant
            .as_deref()
            .is_some_and(|q| q.eq_ignore_ascii_case(rec.quant));
    found.push(FoundModel {
        path,
        name,
        quant,
        size_bytes: meta.len(),
        source: source.to_string(),
        recommended,
    });
}

fn walk_gguf(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        // `metadata` follows links: the Hugging Face cache links snapshots to blobs.
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if meta.is_dir() {
            if depth > 0 {
                walk_gguf(&path, depth - 1, out);
            }
        } else if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("gguf"))
        {
            out.push(path);
        }
    }
}

/// Every file TidyAI can run starts with the four bytes "GGUF".
pub fn is_gguf(path: &Path) -> bool {
    let mut magic = [0u8; 4];
    fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut magic))
        .is_ok()
        && &magic == b"GGUF"
}

/// Ollama keeps models as blobs named by hash, listed in manifest files.
fn ollama_models(models_dir: &Path) -> Vec<(String, PathBuf)> {
    let manifests = models_dir.join("manifests");
    let mut files = Vec::new();
    walk_files(&manifests, 5, &mut files);
    let mut out = Vec::new();
    for manifest in files {
        let Ok(bytes) = fs::read(&manifest) else {
            continue;
        };
        let Ok(json) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
            continue;
        };
        let Some(layers) = json.get("layers").and_then(|l| l.as_array()) else {
            continue;
        };
        let model = layers.iter().find(|l| {
            l.get("mediaType").and_then(|m| m.as_str())
                == Some("application/vnd.ollama.image.model")
        });
        let Some(digest) = model.and_then(|l| l.get("digest")).and_then(|d| d.as_str()) else {
            continue;
        };
        let blob = models_dir.join("blobs").join(digest.replace(':', "-"));
        // manifests/<registry>/<namespace>/<model>/<tag>
        let tag = manifest.file_name().unwrap_or_default().to_string_lossy();
        let model_name = manifest
            .parent()
            .and_then(|p| p.file_name())
            .unwrap_or_default()
            .to_string_lossy();
        out.push((format!("{model_name}:{tag}"), blob));
    }
    out
}

fn walk_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if depth > 0 {
                walk_files(&path, depth - 1, out);
            }
        } else {
            out.push(path);
        }
    }
}

/// Turn a file name like "Qwen_Qwen3-4B-GGUF_Qwen3-4B-Q4_K_M.gguf" into
/// ("Qwen3 4B", Some("Q4_K_M")).
pub fn describe(file_name: &str) -> (String, Option<String>) {
    let stem = file_name
        .trim_end_matches(".gguf")
        .trim_end_matches(".GGUF");
    // The llama.cpp cache prefixes the repo: keep the part after the last '_' run
    // that starts a known model file name, which is the original file name.
    let base = stem.rsplit_once("GGUF_").map(|(_, b)| b).unwrap_or(stem);

    let upper = base.to_uppercase();
    let quant = QUANTS
        .iter()
        .find(|q| upper.contains(*q))
        .map(|q| q.to_string());
    let mut name = base.to_string();
    if let Some(q) = &quant
        && let Some(i) = upper.find(q.as_str())
    {
        name.truncate(i);
    }
    let name = name
        .trim_end_matches(['-', '.', '_', ':'])
        .replace(['-', '_'], " ")
        .replace(" Instruct", "")
        .replace(" instruct", "");
    let name = if name.is_empty() {
        base.to_string()
    } else {
        name
    };
    (name, quant)
}

const QUANTS: &[&str] = &[
    "IQ4_XS", "IQ4_NL", "IQ3_XXS", "IQ3_M", "IQ2_M", "Q2_K", "Q3_K_S", "Q3_K_M", "Q3_K_L",
    "Q4_K_S", "Q4_K_M", "Q4_0", "Q4_1", "Q5_K_S", "Q5_K_M", "Q5_0", "Q6_K", "Q8_0", "BF16", "F16",
    "F32",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_is_complete() {
        for m in CATALOG {
            assert!(m.url.ends_with(m.file) && m.url.contains("/resolve/"));
            assert_eq!(m.sha256.len(), 64);
            // The file name has to lead back to the name shown in the app.
            assert_eq!(describe(m.file).0, m.name);
        }
        assert!(CATALOG.is_sorted_by_key(|m| m.bytes));
    }

    #[test]
    fn describes_llama_cpp_cache_names() {
        assert_eq!(
            describe("Qwen_Qwen3-4B-GGUF_Qwen3-4B-Q4_K_M.gguf"),
            ("Qwen3 4B".to_string(), Some("Q4_K_M".to_string()))
        );
        assert_eq!(
            describe("Llama-3.2-3B-Instruct-Q4_K_M.gguf"),
            ("Llama 3.2 3B".to_string(), Some("Q4_K_M".to_string()))
        );
        assert_eq!(describe("qwen3:4b").1, None);
    }

    #[test]
    fn finds_gguf_files_and_skips_others() {
        let root = std::env::temp_dir().join(format!("tidy-models-{}", std::process::id()));
        let cache = root.join("cache").join("llama.cpp");
        fs::create_dir_all(&cache).unwrap();
        fs::write(
            cache.join("Qwen_Qwen3-4B-GGUF_Qwen3-4B-Q4_K_M.gguf"),
            b"GGUF....",
        )
        .unwrap();
        fs::write(cache.join("broken.gguf"), b"nope").unwrap();
        fs::write(cache.join("mmproj-x.gguf"), b"GGUF").unwrap();

        let ollama = root.join("ollama");
        let manifest = ollama.join("manifests/registry.ollama.ai/library/llama3.2");
        fs::create_dir_all(&manifest).unwrap();
        fs::create_dir_all(ollama.join("blobs")).unwrap();
        fs::write(
            manifest.join("3b"),
            br#"{"layers":[{"mediaType":"application/vnd.ollama.image.model","digest":"sha256:abc"}]}"#,
        )
        .unwrap();
        fs::write(ollama.join("blobs").join("sha256-abc"), b"GGUF1234").unwrap();

        let locations = vec![("llama.cpp cache".to_string(), cache.clone(), 2)];
        let found = detect(&locations, &ollama, &STANDARD);
        fs::remove_dir_all(&root).unwrap();

        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found[0].recommended);
        assert_eq!(found[0].name, "Qwen3 4B");
        assert_eq!(found[1].source, "Ollama");
        assert_eq!(found[1].name, "llama3.2:3b");
    }

    /// llama-server -hf now stores downloads in the Hugging Face cache, where
    /// the snapshot file is a symlink to a blob.
    #[cfg(unix)]
    #[test]
    fn follows_hugging_face_cache_links() {
        let root = std::env::temp_dir().join(format!("tidy-hf-{}", std::process::id()));
        let repo = root.join("hub").join("models--Qwen--Qwen3-4B-GGUF");
        let snap = repo.join("snapshots").join("a1b2c3");
        fs::create_dir_all(&snap).unwrap();
        fs::create_dir_all(repo.join("blobs")).unwrap();
        fs::write(repo.join("blobs").join("deadbeef"), b"GGUF....").unwrap();
        std::os::unix::fs::symlink("../../blobs/deadbeef", snap.join("Qwen3-4B-Q4_K_M.gguf"))
            .unwrap();

        let locations = vec![("Hugging Face cache".to_string(), root.join("hub"), 5)];
        let found = detect(&locations, &root.join("no-ollama"), &STANDARD);
        fs::remove_dir_all(&root).unwrap();

        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].name, "Qwen3 4B");
        assert_eq!(found[0].quant.as_deref(), Some("Q4_K_M"));
        assert_eq!(found[0].source, "Hugging Face cache");
        assert!(found[0].recommended);
    }
}
