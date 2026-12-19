//! CPU, memory, disk and battery figures for the phone's System screen.
//!
//! Only sampled while the phone watches (every 3 s); a message is ~200 bytes.
//! Static details (OS, CPU model) go out once per watch.

use relay_core::proto::v1 as pb;
use std::collections::HashMap;
use sysinfo::{Disks, ProcessRefreshKind, ProcessesToUpdate, System};

pub struct Sampler {
    sys: System,
    disks: Disks,
    battery: Option<starship_battery::Manager>,
    sent_static: bool,
}

impl Sampler {
    pub fn new() -> Option<Sampler> {
        let mut sys = System::new().ok()?;
        // CPU usage is the difference between two refreshes.
        sys.refresh_cpu_usage();
        refresh_processes(&mut sys);
        Some(Sampler {
            sys,
            disks: Disks::new_with_refreshed_list().ok()?,
            battery: starship_battery::Manager::new().ok(),
            sent_static: false,
        })
    }

    pub fn sample(&mut self) -> pb::SystemStats {
        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();
        refresh_processes(&mut self.sys);
        self.disks.refresh(false);

        let mut stats = pb::SystemStats {
            cpu_percent: self.sys.global_cpu_usage(),
            memory_used: self.sys.used_memory(),
            memory_total: self.sys.total_memory(),
            uptime_secs: System::uptime().unwrap_or(0),
            battery_percent: -1,
            top: self.top_processes(),
            ..Default::default()
        };
        if let Some((used, total)) = self.system_disk() {
            stats.disk_used = used;
            stats.disk_total = total;
        }
        if let Some((percent, charging)) = self.battery() {
            stats.battery_percent = percent;
            stats.charging = charging;
        }
        if !self.sent_static {
            self.sent_static = true;
            stats.os_name = System::long_os_version().unwrap_or_default();
            stats.cpu_name = self
                .sys
                .cpus()
                .first()
                .map(|c| c.brand().trim().to_string())
                .unwrap_or_default();
            stats.cpu_cores = self.sys.cpus().len() as u32;
        }
        if crate::demo::enabled() {
            crate::demo::dress_stats(&mut stats);
        }
        stats
    }

    /// The disk the OS lives on.
    fn system_disk(&self) -> Option<(u64, u64)> {
        let mount = if cfg!(target_os = "macos") {
            // "/" is the sealed system volume; user data is on the Data volume.
            "/System/Volumes/Data".to_string()
        } else {
            format!(
                "{}\\",
                std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into())
            )
        };
        let disk = self
            .disks
            .iter()
            .find(|d| d.mount_point().to_string_lossy() == mount)
            .or_else(|| {
                self.disks
                    .iter()
                    .find(|d| d.mount_point() == std::path::Path::new("/"))
            })?;
        let total = disk.total_space();
        Some((total.saturating_sub(disk.available_space()), total))
    }

    fn battery(&self) -> Option<(i32, bool)> {
        let manager = self.battery.as_ref()?;
        let battery = manager.batteries().ok()?.flatten().next()?;
        let percent = battery
            .state_of_charge()
            .get::<starship_battery::units::ratio::percent>();
        let charging = matches!(
            battery.state(),
            starship_battery::State::Charging | starship_battery::State::Full
        );
        Some((percent.round() as i32, charging))
    }

    /// Busiest apps by CPU, helper processes summed under one name.
    fn top_processes(&self) -> Vec<pb::ProcessUsage> {
        let mut by_name: HashMap<String, (f32, u64)> = HashMap::new();
        for p in self.sys.processes().values() {
            let name = p.name().to_string_lossy();
            // "Google Chrome Helper (Renderer)" belongs to "Google Chrome".
            let name = name
                .split(" Helper")
                .next()
                .unwrap_or(&name)
                .trim_end_matches(".exe")
                .to_string();
            let e = by_name.entry(name).or_default();
            e.0 += p.cpu_usage();
            e.1 += p.memory();
        }
        let mut top: Vec<pb::ProcessUsage> = by_name
            .into_iter()
            .filter(|(name, _)| !name.is_empty())
            .map(|(name, (cpu, mem))| pb::ProcessUsage {
                name,
                cpu_percent: cpu,
                memory_bytes: mem,
            })
            .collect();
        top.sort_by(|a, b| b.cpu_percent.total_cmp(&a.cpu_percent));
        top.truncate(5);
        top
    }
}

fn refresh_processes(sys: &mut System) {
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_cpu().with_memory(),
    );
}
