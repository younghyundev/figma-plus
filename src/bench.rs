//! Isolated Files workload. Never read or save the user's session.
use crate::{memory, open, strip, AppHandle, Tab, Url, HOME};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

type Readings = BTreeMap<i32, (u64, u64)>;

fn readings(tabs: &[Tab]) -> Readings {
    std::iter::once(std::process::id() as i32)
        .chain(tabs.iter().filter_map(memory::renderer))
        .filter_map(|pid| {
            memory::usage(pid).map(|u| {
                (
                    pid,
                    (u.ri_phys_footprint, u.ri_user_time + u.ri_system_time),
                )
            })
        })
        .collect()
}

fn median_us(mut op: impl FnMut()) -> f64 {
    let mut times = Vec::new();
    for _ in 0..31 {
        let now = Instant::now();
        op();
        times.push(now.elapsed());
    }
    times.sort_unstable();
    times[15].as_secs_f64() * 1e6
}

fn main_thread<T: Send + 'static>(app: &AppHandle, f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || tx.send(f()).unwrap())
        .unwrap();
    rx.recv_timeout(Duration::from_secs(30)).unwrap()
}

fn run(app: &AppHandle) -> tauri::Result<()> {
    let mut tabs = Vec::new();
    extern "C" {
        fn fp_ns_per_tick() -> f64;
    }
    // The rusage CPU counters are Mach absolute time units.
    let ns_per_tick = unsafe { fp_ns_per_tick() };
    if ns_per_tick == 0. {
        return Err(std::io::Error::other("No Mach clock scale").into());
    }
    for count in [1, 3, 5] {
        while tabs.len() < count {
            let handle = app.clone();
            tabs.push(main_thread(app, move || {
                open(&handle, Url::parse(HOME).unwrap(), false, true)
            })?);
        }
        std::thread::sleep(Duration::from_secs(7));
        let start = Instant::now();
        let mut samples = Vec::new();
        for i in 0..=5 {
            if i > 0 {
                std::thread::sleep(Duration::from_secs(2));
            }
            let views = tabs.clone();
            samples.push(main_thread(app, move || readings(&views)));
        }
        let elapsed = start.elapsed().as_secs_f64();
        let first = &samples[0];
        let last = samples.last().unwrap();
        if first.len() < 2 || samples.iter().any(|s| s.keys().ne(first.keys())) {
            return Err(
                std::io::Error::other("WebContent processes changed or missing; retry").into(),
            );
        }
        let cpu = {
            let ticks = last
                .iter()
                .map(|(pid, (_, t))| t.saturating_sub(first[pid].1))
                .sum::<u64>();
            format!("{:.2}", ticks as f64 * ns_per_tick / elapsed / 1e7)
        };
        let mut mib: Vec<_> = samples
            .iter()
            .map(|s| s.values().map(|v| v.0).sum::<u64>() as f64 / 1048576.)
            .collect();
        mib.sort_by(f64::total_cmp);
        let handle = app.clone();
        let views = tabs.clone();
        let (refresh, reselect, switch, focused) = main_thread(app, move || {
            let refresh = median_us(|| {
                memory::refresh(&handle);
            });
            let reselect = median_us(|| strip::select(views.last().unwrap()).unwrap());
            let focused = views.last().unwrap().window().is_focused().unwrap();
            let switch = if views.len() > 1 {
                let mut i = 0;
                let us = median_us(|| {
                    strip::select(&views[i]).unwrap();
                    i = (i + 1) % views.len();
                });
                format!("{us:.1}")
            } else {
                "n/a".into()
            };
            (refresh, reselect, switch, focused)
        });
        eprintln!("tabs={count} processes={} host_web_median_MiB={:.1} cpu_pct={cpu} refresh_us={refresh:.1} reselect_us={reselect:.1} focused={focused} switch_us={switch}",first.len(),(mib[2]+mib[3])/2.);
    }
    Ok(())
}

pub fn start(app: AppHandle) {
    std::thread::spawn(move || {
        let status = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&app)));
        if matches!(status, Ok(Ok(()))) {
            app.exit(0)
        } else {
            eprintln!("Benchmark failed");
            app.exit(1)
        }
    });
}
