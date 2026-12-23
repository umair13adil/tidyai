//! What this computer can run, to recommend a model that fits.

use crate::models::{self, CatalogModel};
use serde::Serialize;
use std::{
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const GIB: f64 = 1_073_741_824.0;

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Hardware {
    /// "this PC" or "your Mac".
    pub machine: String,
    pub memory_gb: u64,
    pub cpu: String,
    pub cores: usize,
    /// The graphics card the AI engine can use, if there is one.
    pub gpu: Option<Gpu>,
    /// Free space on the drive that holds the models.
    pub free_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Gpu {
    pub name: String,
    pub memory_gb: f64,
    /// Has its own memory, so it is much faster than the processor.
    pub dedicated: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Recommendation {
    pub id: &'static str,
    /// One sentence for the user.
    pub reason: String,
}

/// `engine` is llama-server: what it can use matters, not what Windows lists.
pub fn detect(engine: Option<&Path>, models_dir: &Path) -> Hardware {
    let (memory, cpu, cores) = sysinfo::System::new()
        .map(|mut sys| {
            sys.refresh_memory();
            sys.refresh_cpu_all();
            let cpu = sys.cpus().first().map(|c| c.brand().trim().to_string());
            (
                sys.total_memory(),
                cpu.unwrap_or_default(),
                sys.cpus().len(),
            )
        })
        .unwrap_or((8_000_000_000, String::new(), 4));
    Hardware {
        machine: if cfg!(target_os = "macos") {
            "your Mac"
        } else {
            "this PC"
        }
        .into(),
        memory_gb: (memory as f64 / GIB).round() as u64,
        cpu,
        cores,
        gpu: engine.and_then(list_devices).and_then(|t| parse_gpu(&t)),
        free_bytes: free_space(models_dir),
    }
}

pub fn free_space(dir: &Path) -> Option<u64> {
    let disks = sysinfo::Disks::new_with_refreshed_list().ok()?;
    let dir = dir.ancestors().find_map(|d| d.canonicalize().ok())?;
    disks
        .iter()
        .filter(|d| dir.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| d.available_space())
}

/// Asks the engine which graphics cards it can use. A broken driver can hang or
/// crash it, so this runs in its own process with a time limit.
fn list_devices(engine: &Path) -> Option<String> {
    let mut cmd = Command::new(engine);
    cmd.arg("--list-devices")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    crate::llm::server::hide_window(&mut cmd);
    let mut child = cmd.spawn().ok()?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() < Duration::from_secs(10) => {
                std::thread::sleep(Duration::from_millis(50));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let out = child.wait_with_output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Reads lines such as `  Vulkan0: NVIDIA GeForce RTX 3060 (12288 MiB, 11500 MiB free)`
/// and picks the best card.
fn parse_gpu(text: &str) -> Option<Gpu> {
    text.lines()
        .filter_map(|line| {
            let (_, rest) = line.trim().split_once(": ")?;
            let (name, memory) = rest.rsplit_once(" (")?;
            let mib: f64 = memory.split_once(" MiB")?.0.parse().ok()?;
            Some(Gpu {
                name: name.trim().to_string(),
                memory_gb: (mib / 102.4).round() / 10.0,
                dedicated: is_dedicated(name),
            })
        })
        .max_by(|a, b| {
            (a.dedicated, a.memory_gb)
                .partial_cmp(&(b.dedicated, b.memory_gb))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
}

/// Vulkan reports shared memory for built-in graphics, so the size alone would
/// make them look like large graphics cards.
fn is_dedicated(name: &str) -> bool {
    let n = name.to_lowercase();
    let any = |words: &[&str]| words.iter().any(|w| n.contains(w));
    any(&["nvidia", "geforce", "quadro", "radeon rx", "radeon pro"])
        || (n.contains("arc") && any(&[" a3", " a5", " a7", " b5", " b7", " pro "]))
}

/// The largest model file that runs at a good speed. A dedicated graphics card should
/// hold it whole. Otherwise it is a little more than the model TidyAI recommends.
pub fn comfortable_bytes(hw: &Hardware, rec: &CatalogModel) -> u64 {
    let card = hw.gpu.as_ref().filter(|g| g.dedicated);
    let on_card = card.map_or(0, |g| (g.memory_gb * 0.8 * 1e9) as u64);
    (rec.bytes * 8 / 5).max(on_card)
}

/// The best model that leaves enough memory for other apps.
pub fn recommend(hw: &Hardware) -> Recommendation {
    let fits = |m: &CatalogModel| hw.free_bytes.is_none_or(|free| free >= m.space_needed());
    let machine = &hw.machine;
    let gb = hw.memory_gb;
    let gpu = hw.gpu.as_ref().filter(|g| g.dedicated);

    let (mut pick, mut reason) = match gpu {
        Some(g) if g.memory_gb >= 7.5 && gb >= models::LARGE.min_memory_gb => (
            models::LARGE,
            format!(
                "{} has {gb} GB of memory and a {} with {:.0} GB, enough for the most capable model.",
                capital(machine),
                g.name,
                g.memory_gb
            ),
        ),
        _ if gb < models::STANDARD.min_memory_gb => (
            models::SMALL,
            format!(
                "{} has {gb} GB of memory. This model is small enough to leave room for your other apps.",
                capital(machine)
            ),
        ),
        None if hw.cores < 4 => (
            models::SMALL,
            format!(
                "{} has {} processor cores, so a larger model would be slow.",
                capital(machine),
                hw.cores
            ),
        ),
        _ => (
            models::STANDARD,
            format!(
                "{} has {gb} GB of memory. This model gives the best mix of speed and accuracy on it.",
                capital(machine)
            ),
        ),
    };
    if !fits(&pick)
        && let Some(smaller) = [models::STANDARD, models::SMALL]
            .into_iter()
            .find(|m| m.bytes < pick.bytes && fits(m))
    {
        reason = format!(
            "The drive has {} free. This is the best model that fits.",
            crate::skills::human_bytes(hw.free_bytes.unwrap_or(0))
        );
        pick = smaller;
    }
    Recommendation {
        id: pick.id,
        reason,
    }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pc(memory_gb: u64, cores: usize, gpu: Option<(&str, f64)>, free_gb: u64) -> Hardware {
        Hardware {
            machine: "this PC".into(),
            memory_gb,
            cpu: String::new(),
            cores,
            gpu: gpu.map(|(name, memory_gb)| Gpu {
                name: name.into(),
                memory_gb,
                dedicated: is_dedicated(name),
            }),
            free_bytes: Some(free_gb * 1_000_000_000),
        }
    }

    #[test]
    fn recommends_by_hardware() {
        let id = |hw: Hardware| recommend(&hw).id;
        let rtx = Some(("NVIDIA GeForce RTX 3060", 12.0));
        let iris = Some(("Intel(R) Iris(R) Xe Graphics", 15.8));
        assert_eq!(id(pc(4, 4, None, 100)), models::SMALL.id);
        assert_eq!(id(pc(8, 8, None, 100)), models::STANDARD.id);
        assert_eq!(id(pc(8, 2, None, 100)), models::SMALL.id);
        assert_eq!(id(pc(32, 16, rtx, 100)), models::LARGE.id);
        // Built-in graphics share the computer's memory.
        assert_eq!(id(pc(32, 16, iris, 100)), models::STANDARD.id);
        // Not enough memory next to the graphics card.
        assert_eq!(id(pc(8, 8, rtx, 100)), models::STANDARD.id);
        // Not enough disk space for the better models.
        assert_eq!(id(pc(32, 16, rtx, 5)), models::STANDARD.id);
        assert_eq!(id(pc(32, 16, rtx, 3)), models::SMALL.id);
    }

    #[test]
    fn reads_the_engines_device_list() {
        let text = "Available devices:\n  Vulkan0: Intel(R) UHD Graphics 630 (16294 MiB, 15480 MiB free)\n  Vulkan1: NVIDIA GeForce GTX 1650 (4096 MiB, 3300 MiB free)\n";
        let gpu = parse_gpu(text).unwrap();
        assert_eq!(gpu.name, "NVIDIA GeForce GTX 1650");
        assert_eq!(gpu.memory_gb, 4.0);
        assert!(gpu.dedicated);
        assert_eq!(parse_gpu("Available devices:\n  (none)\n"), None);
        assert!(!is_dedicated("AMD Radeon(TM) Graphics"));
        assert!(!is_dedicated("Intel(R) Arc(TM) Graphics"));
        assert!(is_dedicated("Intel(R) Arc(TM) A770 Graphics"));
        assert!(is_dedicated("AMD Radeon RX 6600"));
    }
}
