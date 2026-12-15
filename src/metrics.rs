use anyhow::{Context, Result, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
    process,
    time::Instant,
};

struct Usage {
    pss_kib: u64,
    ticks: u64,
    processes: usize,
}

fn process_usage(pid: u32) -> Result<(u64, u64)> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat"))?;
    let mut fields = stat
        .rsplit_once(')')
        .context("invalid stat")?
        .1
        .split_whitespace();
    let user: u64 = fields.nth(11).context("missing utime")?.parse()?;
    let system: u64 = fields.next().context("missing stime")?.parse()?;
    let memory = fs::read_to_string(format!("/proc/{pid}/smaps_rollup"))?;
    let pss = memory
        .lines()
        .find_map(|l| l.strip_prefix("Pss:"))
        .and_then(|l| l.split_whitespace().next())
        .context("missing PSS")?
        .parse()?;
    Ok((pss, user + system))
}

fn spotify_scope(pid: u32) -> Option<PathBuf> {
    let data = fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
    let group = data.lines().find_map(|line| line.strip_prefix("0::/"))?;
    let path = Path::new(group);
    // Do not attribute a shared desktop or terminal slice to Spotify.
    let name = path.file_name()?.to_str()?;
    (name.contains("spotify") && name.ends_with(".scope"))
        .then(|| Path::new("/sys/fs/cgroup").join(path).join("cgroup.procs"))
}

impl Usage {
    fn measure(pids: &[u32]) -> Result<Self> {
        let mut usage = Usage {
            pss_kib: 0,
            ticks: 0,
            processes: pids.len(),
        };
        for &pid in pids {
            let (pss, ticks) = process_usage(pid)?;
            usage.pss_kib += pss;
            usage.ticks += ticks;
        }
        Ok(usage)
    }
    fn mb(&self) -> f64 {
        self.pss_kib as f64 * 1024.0 / 1_000_000.0
    }
}

pub struct Sample {
    time: Instant,
    probe: Usage,
    desktop: Usage,
    pids: Vec<u32>,
    scope: bool,
}

impl Sample {
    pub fn capture(pid: u32) -> Result<Self> {
        let time = Instant::now();
        let scope = spotify_scope(pid);
        let mut pids = if let Some(path) = &scope {
            fs::read_to_string(path)?
                .split_whitespace()
                .map(str::parse)
                .collect::<Result<Vec<u32>, _>>()?
        } else {
            vec![pid]
        };
        pids.sort_unstable();
        ensure!(pids.contains(&pid), "Spotify exited while sampling");
        let desktop = Usage::measure(&pids)?;
        Ok(Self {
            time,
            probe: Usage::measure(&[process::id()])?,
            desktop,
            pids,
            scope: scope.is_some(),
        })
    }

    pub fn memory(&self) {
        let scope = if self.scope {
            "app-scope"
        } else {
            "owner-only"
        };
        println!(
            "memory_scope={scope} desktop_processes={} probe_pss_mb={:.2} desktop_pss_mb={:.2} combined_pss_mb={:.2}",
            self.desktop.processes,
            self.probe.mb(),
            self.desktop.mb(),
            self.probe.mb() + self.desktop.mb()
        );
    }

    pub fn report(&self, start: &Self) -> Result<()> {
        self.memory();
        if self.pids != start.pids {
            println!("cpu=unavailable (player process list changed)");
            return Ok(());
        }
        let ticks = process::Command::new("getconf").arg("CLK_TCK").output()?;
        let hz: f64 = std::str::from_utf8(&ticks.stdout)?.trim().parse()?;
        let scale = 100.0 / (hz * self.time.duration_since(start.time).as_secs_f64());
        println!(
            "probe_cpu_pct={:.2} desktop_cpu_pct={:.2} (one logical CPU = 100%)",
            self.probe.ticks.saturating_sub(start.probe.ticks) as f64 * scale,
            self.desktop.ticks.saturating_sub(start.desktop.ticks) as f64 * scale
        );
        Ok(())
    }
}
