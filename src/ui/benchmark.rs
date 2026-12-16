//! The benchmark runs only in an isolated demo window. All times end at GPUI
//! callbacks, which do not include the final compositor scanout.
use super::*;
use std::hint::black_box;

const SWITCHES: usize = 60;
const FRAMES: usize = 300;

#[derive(Default)]
struct Run {
    changes: Vec<u128>,
    navigation: Vec<u128>,
    frame_times: Vec<u128>,
    start: Option<Instant>,
}

fn stats(label: &str, mut times: Vec<u128>) {
    if times.is_empty() {
        return;
    }
    times.sort_unstable();
    let percentile = |p: usize| times[(p * times.len()).div_ceil(100) - 1];
    println!(
        "{label}_count={} {label}_median_us={} {label}_p95_us={} {label}_max_us={}",
        times.len(),
        percentile(50),
        percentile(95),
        percentile(100),
    );
}

pub(super) fn start(music: &mut Music, window: &mut Window, cx: &mut Context<Music>) {
    println!(
        "first_frame_callback_ms={:.2} scale={:.2}",
        music.started.elapsed().as_secs_f64() * 1000.,
        window.scale_factor()
    );
    if let Some(specs) = window.gpu_specs() {
        println!(
            "gpu={:?} driver={:?} software={}",
            specs.device_name, specs.driver_name, specs.is_software_emulated
        );
    }
    if let Ok(pss) = crate::metrics::pss_mb() {
        println!("first_frame_pss_mb={pss:.2}");
    }
    // A large synthetic workload must not occupy the event loop before a timed frame.
    cx.spawn_in(window, async move |this, cx| {
        let catalog = cx.background_executor().spawn(async { prepare() }).await;
        let _ = this.update_in(cx, |music, window, cx| {
            music.catalog = catalog;
            Run::default().advance(music, window, cx);
        });
    })
    .detach();
}

fn prepare() -> Catalog {
    let mut catalog = demo::collection();
    let started = Instant::now();
    catalog.insert(Page::Liked, catalog::synthetic(100_000));
    println!(
        "generate_and_index_ms={:.2}",
        started.elapsed().as_secs_f64() * 1000.
    );
    let mut searches = Vec::new();
    for _ in 0..5 {
        for query in [
            "northern",
            "north lig",
            "lights 056",
            "99999",
            "session 133",
            "missing title",
            "enble 20",
        ] {
            let start = Instant::now();
            black_box(catalog.search(black_box(query)));
            searches.push(start.elapsed().as_micros());
        }
    }
    stats("search_100k", searches);
    catalog
}

impl Run {
    fn advance(mut self, music: &mut Music, window: &mut Window, cx: &mut Context<Music>) {
        let navigating = self.navigation.len() < SWITCHES;
        let start = Instant::now();
        if navigating {
            // Land on the 100k-row collection before the continuous scroll.
            let page = match self.navigation.len() % 3 {
                0 => Page::Albums,
                1 => Page::Recent,
                _ => Page::Liked,
            };
            music.go(page, cx);
            self.changes.push(start.elapsed().as_micros());
        } else {
            let elapsed = self.start.get_or_insert(start).elapsed();
            if self.frame_times.len() == FRAMES || elapsed > Duration::from_secs(12) {
                let fps = self.frame_times.len() as f64 / elapsed.as_secs_f64();
                stats("cached_state", self.changes);
                stats("navigation_frame", self.navigation);
                stats("scroll_frame", self.frame_times);
                println!("scroll_fps={fps:.1}");
                if let Ok(pss) = crate::metrics::pss_mb() {
                    println!("scroll_100k_pss_mb={pss:.2}");
                }
                println!("gpu_allocated={}", crate::metrics::gpu_memory());
                window.remove_window();
                return;
            }
            music
                .list
                .scroll_to_item((self.frame_times.len() + 1) * 3, ScrollStrategy::Top);
            cx.notify();
        }
        let this = cx.entity().downgrade();
        window.on_next_frame(move |window, cx| {
            let elapsed = start.elapsed().as_micros();
            if navigating {
                self.navigation.push(elapsed);
            } else {
                self.frame_times.push(elapsed);
            }
            let _ = this.update(cx, |music, cx| self.advance(music, window, cx));
        });
    }
}
